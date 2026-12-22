data "azurerm_client_config" "current" {}

locals {
  tags      = { projekt = "spotpris" }
  namespace = "spotpris"
}

# Navne på lagerkonto og registry skal være unikke i hele Azure.
resource "random_string" "suffix" {
  length  = 6
  upper   = false
  special = false
}

# Budgetalarmen dækker hele abonnementet (også MC_-gruppen) og oprettes før alt andet.
resource "azurerm_consumption_budget_subscription" "spotpris" {
  name            = "spotpris-budget"
  subscription_id = "/subscriptions/${data.azurerm_client_config.current.subscription_id}"
  amount          = var.budget_amount
  time_grain      = "Monthly"

  time_period {
    start_date = formatdate("YYYY-MM-01'T'00:00:00Z", plantimestamp())
  }

  dynamic "notification" {
    for_each = { faktisk_50 = [50, "Actual"], faktisk_90 = [90, "Actual"], forventet = [100, "Forecasted"] }
    content {
      threshold      = notification.value[0]
      threshold_type = notification.value[1]
      operator       = "GreaterThan"
      contact_emails = [var.budget_email]
    }
  }

  # Startdatoen skifter hver måned og må ikke give en ændring.
  lifecycle {
    ignore_changes = [time_period]
  }
}

resource "azurerm_resource_group" "spotpris" {
  name     = "spotpris"
  location = var.location
  tags     = local.tags

  depends_on = [azurerm_consumption_budget_subscription.spotpris]
}

resource "azurerm_container_registry" "spotpris" {
  name                = "spotpris${random_string.suffix.result}"
  resource_group_name = azurerm_resource_group.spotpris.name
  location            = azurerm_resource_group.spotpris.location
  sku                 = "Basic"
  admin_enabled       = false
  tags                = local.tags
}

# API-serveren er offentlig som standard, for en bærbar skifter adresse. Den kræver login og
# kan begrænses med api_authorized_ip_ranges. Se docs/sikkerhed.md.
#trivy:ignore:AZU-0041
resource "azurerm_kubernetes_cluster" "spotpris" {
  name                = "spotpris"
  resource_group_name = azurerm_resource_group.spotpris.name
  location            = azurerm_resource_group.spotpris.location
  node_resource_group = "MC_spotpris"
  dns_prefix          = "spotpris"
  kubernetes_version  = var.kubernetes_version
  sku_tier            = "Free"
  tags                = local.tags

  role_based_access_control_enabled = true

  oidc_issuer_enabled       = true
  workload_identity_enabled = true

  default_node_pool {
    name       = "system"
    vm_size    = var.node_vm_size
    node_count = 1
    # Standard er 128 GB, og den koster mere, end der er brug for.
    os_disk_size_gb = 64
    # Færre pods giver mindre reserveret hukommelse på en lille node.
    max_pods = 50

    upgrade_settings {
      max_surge = "10%"
    }
  }

  identity {
    type = "SystemAssigned"
  }

  # Cilium håndhæver NetworkPolicies.
  network_profile {
    network_plugin      = "azure"
    network_plugin_mode = "overlay"
    network_data_plane  = "cilium"
    network_policy      = "cilium"
    load_balancer_sku   = "standard"
  }

  # Én fast node; ingen automatisk oprettelse af flere.
  node_provisioning_profile {
    mode = "Manual"
  }

  storage_profile {
    blob_driver_enabled = true
  }

  dynamic "api_server_access_profile" {
    for_each = length(var.api_authorized_ip_ranges) > 0 ? [1] : []
    content {
      authorized_ip_ranges = var.api_authorized_ip_ranges
    }
  }
}

# Noden henter images fra registry'et uden kodeord.
resource "azurerm_role_assignment" "acr_pull" {
  scope                            = azurerm_container_registry.spotpris.id
  role_definition_name             = "AcrPull"
  principal_id                     = azurerm_kubernetes_cluster.spotpris.kubelet_identity[0].object_id
  skip_service_principal_aad_check = true
}

# Ingen netværksregler: det ville kræve et selvstyret VNet. Uden kontonøgler og anonym adgang
# skal der stadig et Entra-token med en rolle på containeren til. Se docs/sikkerhed.md.
#trivy:ignore:AZU-0012
resource "azurerm_storage_account" "spotpris" {
  name                     = "spotpris${random_string.suffix.result}"
  resource_group_name      = azurerm_resource_group.spotpris.name
  location                 = azurerm_resource_group.spotpris.location
  account_tier             = "Standard"
  account_replication_type = "LRS"
  account_kind             = "StorageV2"
  min_tls_version          = "TLS1_2"
  tags                     = local.tags

  # Ingen kontonøgler og ingen anonym adgang: kun Entra-identiteter med en rolle.
  shared_access_key_enabled       = false
  default_to_oauth_authentication = true
  allow_nested_items_to_be_public = false

  blob_properties {
    # En slettet eller overskrevet modelfil kan hentes tilbage i en uge.
    delete_retention_policy {
      days = 7
    }
  }
}

resource "azurerm_storage_container" "data" {
  name               = "data"
  storage_account_id = azurerm_storage_account.spotpris.id
}

# To identiteter: serveren må kun læse, jobs må skrive. Hver er bundet til én
# ServiceAccount i klyngen (workload identity), så ingen nøgler gemmes nogen steder.
locals {
  identities = {
    reader = { service_account = "spotpris-serving", role = "Storage Blob Data Reader" }
    writer = { service_account = "spotpris-job", role = "Storage Blob Data Contributor" }
  }
}

resource "azurerm_user_assigned_identity" "data" {
  for_each            = local.identities
  name                = "spotpris-${each.key}"
  resource_group_name = azurerm_resource_group.spotpris.name
  location            = azurerm_resource_group.spotpris.location
  tags                = local.tags
}

resource "azurerm_federated_identity_credential" "data" {
  for_each                  = local.identities
  name                      = "spotpris-${each.key}"
  user_assigned_identity_id = azurerm_user_assigned_identity.data[each.key].id
  issuer                    = azurerm_kubernetes_cluster.spotpris.oidc_issuer_url
  subject                   = "system:serviceaccount:${local.namespace}:${each.value.service_account}"
  audience                  = ["api://AzureADTokenExchange"]
}

resource "azurerm_role_assignment" "data" {
  for_each             = local.identities
  scope                = azurerm_storage_container.data.id
  role_definition_name = each.value.role
  principal_id         = azurerm_user_assigned_identity.data[each.key].principal_id
  principal_type       = "ServicePrincipal"
}
