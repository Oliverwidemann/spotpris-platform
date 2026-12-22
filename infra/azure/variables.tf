variable "location" {
  description = "Region. Studieabonnementet tillader kun få (policyen sys.regionrestriction)."
  type        = string
  default     = "swedencentral"

  validation {
    condition = contains(
      ["swedencentral", "germanywestcentral", "polandcentral", "belgiumcentral", "switzerlandnorth"],
      var.location
    )
    error_message = "Regionen er ikke tilladt for abonnementet."
  }
}

variable "node_vm_size" {
  description = "Nodens størrelse. Standard er ARM (2 vCPU, 8 GB): billigere end x86, og images kan bygges uden emulering på en Mac."
  type        = string
  default     = "Standard_B2ps_v2"
}

variable "kubernetes_version" {
  description = "Samme minor-version som k3d, så de to miljøer kan sammenlignes."
  type        = string
  default     = "1.36"
}

variable "budget_email" {
  description = "Modtager af budgetalarmen. Sættes i terraform.tfvars (ignoreret) eller TF_VAR_budget_email."
  type        = string
  sensitive   = true

  validation {
    condition     = can(regex("^[^@\\s]+@[^@\\s]+\\.[^@\\s]+$", var.budget_email))
    error_message = "budget_email skal være en emailadresse."
  }
  validation {
    condition     = !endswith(lower(var.budget_email), "@example.com")
    error_message = "budget_email er stadig eksemplet; så når budgetalarmen ikke frem."
  }
}

variable "budget_amount" {
  description = "Månedligt budget i abonnementets valuta. Kun en alarm; det er spending limit, der stopper forbruget."
  type        = number
  default     = 10
}

variable "api_authorized_ip_ranges" {
  description = "IP-intervaller (CIDR), der må nå API-serveren. Tom liste: alle, der kan logge ind."
  type        = list(string)
  default     = []
}
