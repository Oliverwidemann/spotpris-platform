terraform {
  required_version = ">= 1.17.0, < 2.0.0"
  required_providers {
    azurerm = { source = "hashicorp/azurerm", version = "5.16.0" }
    random  = { source = "hashicorp/random", version = "3.9.1" }
  }
  # State ligger lokalt. scripts/azure-state.sh giver stien (.git/spotpris-terraform/) til
  # `terraform init`. Mistes den, ryddes der op med scripts/azure-down.sh.
  backend "local" {}
}

# Abonnementet vælges med ARM_SUBSCRIPTION_ID, så intet id står i git.
provider "azurerm" {
  # `terraform plan` må ikke ændre noget. Resource providers registreres af azure-up.sh.
  resource_provider_registrations = "none"
  # Lagerkontoen har ingen nøgler, så alt sker med Entra-login.
  storage_use_azuread = true

  features {
    resource_group {
      # Azure opretter selv småting i grupperne. De må ikke stoppe en nedrivning.
      prevent_deletion_if_contains_resources = false
    }
    storage {
      # Containeren oprettes gennem styrings-API'et. Uden dette kræver provideren
      # dataroller til den, der kører Terraform.
      data_plane_available = false
    }
  }
}
