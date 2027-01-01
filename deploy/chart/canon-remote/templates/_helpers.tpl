{{- define "canon-remote.name" -}}
{{- if .Values.fullnameOverride -}}{{ .Values.fullnameOverride }}
{{- else if contains "canon-server" .Release.Name -}}{{ .Release.Name }}
{{- else -}}{{ .Release.Name }}-canon-server
{{- end -}}
{{- end -}}
{{- define "canon-remote.image" -}}{{ .Values.image.repository }}:{{ .Values.image.tag | default .Chart.AppVersion }}{{ with .Values.image.digest }}@{{ . }}{{ end }}{{- end -}}
{{- define "canon-remote.selector" -}}
app.kubernetes.io/name: canon-server
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}
{{- define "canon-remote.labels" -}}
{{ include "canon-remote.selector" . }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/part-of: canon-remote
{{- end -}}

{{/* The settings file: `settings`, and the paths of what the chart mounts. */}}
{{- define "canon-remote.settings" -}}
{{- if or (hasKey .Values "canonServer") (hasKey .Values "forgejo") -}}
{{- fail "these values (`canonServer`, `forgejo`) are of the chart before 0.63, which ran another server: install this chart as a new release, see docs/remote/100-migrate.md" -}}
{{- end -}}
{{- if .Release.IsUpgrade -}}
{{- if lookup "v1" "Service" .Release.Namespace (printf "%s-forgejo-http" .Release.Name) -}}
{{- fail (printf "the release %s runs the Forgejo of the chart before 0.63, and this upgrade would remove it: install this chart as a new release, see docs/remote/100-migrate.md" .Release.Name) -}}
{{- end -}}
{{- end -}}
{{- $settings := deepCopy .Values.settings -}}
{{- $sources := list -}}
{{- range $settings.owners }}{{ $sources = append $sources .code }}{{ end -}}
{{- $_ := set $settings "data" "/var/lib/canon" -}}
{{- if .Values.backup.enabled }}{{ $_ := set $settings "backup" (dict "dir" "/var/backup/canon") }}{{ else }}{{ $_ := unset $settings "backup" }}{{ end -}}
{{- if has "mirror" $sources -}}
{{- $_ := required "an owner takes its code from the mirror: name its Secret in secrets.mirror.name" .Values.secrets.mirror.name -}}
{{- $_ := set $settings "mirror" (merge (dict "usernameFile" "/etc/canon/mirror/username" "tokenFile" "/etc/canon/mirror/token") ($settings.mirror | default dict)) -}}
{{- else -}}{{- $_ := unset $settings "mirror" -}}
{{- end -}}
{{- if $settings.records -}}
{{- $_ := required "settings.records needs who may write to the git host: name its Secret in secrets.records.name" .Values.secrets.records.name -}}
{{- $_ := set $settings "records" (merge (dict "usernameFile" "/etc/canon/records/username" "tokenFile" "/etc/canon/records/token") $settings.records) -}}
{{- end -}}
{{- if $settings.archive -}}
{{- $_ := required "settings.archive needs the lake's address and key: name their Secret in secrets.archive.name" .Values.secrets.archive.name -}}
{{- $_ := set $settings "archive" (merge (dict "catalogFile" "/etc/canon/archive/catalog" "accessKeyIdFile" "/etc/canon/archive/access-key-id" "secretAccessKeyFile" "/etc/canon/archive/secret-access-key") $settings.archive) -}}
{{- end -}}
{{- if has "github-app" $sources -}}
{{- $_ := required "an owner takes its code from the GitHub App: name its Secret in secrets.githubApp.name" .Values.secrets.githubApp.name -}}
{{- $_ := set $settings "githubApp" (merge (dict "appIdFile" "/etc/canon/github/app-id" "privateKeyFile" "/etc/canon/github/private-key.pem" "webhookSecretFile" "/etc/canon/github/webhook-secret") ($settings.githubApp | default dict) (dict "webhookPath" "/webhooks/github")) -}}
{{- else -}}{{- $_ := unset $settings "githubApp" -}}
{{- end -}}
{{- if $settings.signOn -}}
{{- $_ := required "settings.signOn needs the list of who may approve: name its Secret in secrets.approvers.name" .Values.secrets.approvers.name -}}
{{- $_ := set $settings "approversFile" "/etc/canon/approvers/approvers" -}}
{{- end -}}
{{- if and $settings.directives .Values.secrets.directives .Values.secrets.directives.name -}}
{{- $_ := set $settings "directives" (merge (dict "tokenFile" "/etc/canon/directives/token") $settings.directives) -}}
{{- end -}}
{{- if and $settings.actuals .Values.secrets.actuals .Values.secrets.actuals.name -}}
{{- $_ := set $settings "actuals" (merge (dict "passwordFile" "/etc/canon/actuals/password") $settings.actuals) -}}
{{- end -}}
{{- toYaml $settings -}}
{{- end -}}
