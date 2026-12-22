output "resource_group" {
  value = azurerm_resource_group.spotpris.name
}

output "cluster_name" {
  value = azurerm_kubernetes_cluster.spotpris.name
}

output "node_vm_size" {
  value = var.node_vm_size
}

output "location" {
  value = var.location
}

output "acr_name" {
  value = azurerm_container_registry.spotpris.name
}

output "acr_login_server" {
  value = azurerm_container_registry.spotpris.login_server
}

output "storage_account" {
  value = azurerm_storage_account.spotpris.name
}

output "reader_client_id" {
  value = azurerm_user_assigned_identity.data["reader"].client_id
}

output "writer_client_id" {
  value = azurerm_user_assigned_identity.data["writer"].client_id
}
