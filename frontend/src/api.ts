// Cliente de la API de MiDrive. Todo va con credentials: 'same-origin'
// para que la cookie de sesión viaje sola (HttpOnly, la lee el navegador).

export interface FileInfo {
  id: string
  name: string
  is_dir: boolean
  size: number
  mime?: string
  parent_id: string | null
  owner: string
  sha256?: string
  created_at: string
  updated_at: string
  deleted_at?: string | null
  favorite?: boolean
  cloud_state?: string
  integrity_status?: string
  integrity_checked_at?: string
  color_tag?: string
  note?: string
}

export interface UserInfo {
  id: string
  username: string
}

export interface PathItem {
  id: string
  name: string
  is_dir: boolean
}

export class ApiError extends Error {
  status: number
  retryAfter?: number
  constructor(status: number, message: string, retryAfter?: number) {
    super(message)
    this.status = status
    this.retryAfter = retryAfter
  }
}

async function api<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, { credentials: 'same-origin', ...init })
  if (!res.ok) {
    // El backend responde {"error": "..."}; si no, texto plano del error.
    let msg = `Error ${res.status}`
    try {
      const data = (await res.json()) as { error?: string }
      if (data.error) msg = data.error
    } catch {
      /* cuerpo no-JSON: se queda el genérico */
    }
    const ra = Number(res.headers.get('retry-after') || '')
    throw new ApiError(res.status, msg, Number.isFinite(ra) && ra > 0 ? ra : undefined)
  }
  if (res.status === 204) return undefined as T
  return (await res.json()) as T
}

function jsonPost<T>(path: string, body: unknown): Promise<T> {
  return api<T>(path, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  })
}

// --- Sesión ---
export const getConfig = () =>
  api<{ allow_registration: boolean; public_url?: string | null }>('/api/config')
export const getMe = () => api<UserInfo>('/api/me')
export type LoginResponse =
  | UserInfo
  | { requires_2fa: true; challenge_token: string }
export const login = (username: string, password: string) =>
  jsonPost<LoginResponse>('/api/login', { username, password })
export const login2fa = (challenge_token: string, code: string) =>
  jsonPost<UserInfo>('/api/login/2fa', { challenge_token, code })

// --- 2FA e integridad (Parte 1) ---
export interface TwoFaStatus {
  enabled: boolean
  pending: boolean
}
export const get2faStatus = () => api<TwoFaStatus>('/api/me/2fa')
export const setup2fa = (password: string) =>
  jsonPost<{ secret: string; otpauth_url: string; recovery_codes: string[] }>('/api/me/2fa/setup', { password })
export const enable2fa = (code: string) => jsonPost<void>('/api/me/2fa/enable', { code })
export const disable2fa = (password: string, code: string) =>
  jsonPost<void>('/api/me/2fa/disable', { password, code })
export const regenRecovery = (password: string) =>
  jsonPost<{ recovery_codes: string[] }>('/api/me/2fa/recovery', { password })
export interface IntegrityStatus {
  checked: number
  ok: number
  missing: number
  corrupt: number
  issues: FileInfo[]
}
export const getIntegrityStatus = () => api<IntegrityStatus>('/api/settings/integrity')
export const runIntegrityCheck = () =>
  jsonPost<{ checked: number; ok: number; missing: number; corrupt: number }>('/api/settings/integrity/run', {})
export const register = (username: string, password: string) =>
  jsonPost<UserInfo>('/api/register', { username, password })
export const logout = () => jsonPost<unknown>('/api/logout', {})

// --- Archivos ---
export const listFolder = (parentId: string | null) =>
  api<FileInfo[]>(parentId ? `/api/files?parent_id=${encodeURIComponent(parentId)}` : '/api/files')
export const searchFiles = (q: string) =>
  api<FileInfo[]>(`/api/search?q=${encodeURIComponent(q)}`)
export interface AdvancedSearch {
  q?: string
  name?: string
  type?: string
  from?: string
  to?: string
  min_size?: number
  max_size?: number
  content?: string
}
export const advancedSearch = (params: AdvancedSearch) =>
  api<FileInfo[]>(`/api/search?${new URLSearchParams(Object.entries(params).filter(([, value]) => value !== undefined && value !== '') as string[][])}`)
export const updateMetadata = (id: string, metadata: { color_tag?: string | null; note?: string | null }) =>
  api<FileInfo>(`/api/files/${encodeURIComponent(id)}/metadata`, {
    method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(metadata),
  })
export interface AdminUser {
  id: string; username: string; created_at: string; is_admin: boolean; quota_bytes: number | null; used_bytes: number
}
export const listAdminUsers = () => api<AdminUser[]>('/api/admin/users')
export const setUserQuota = (id: string, quota_bytes: number | null) =>
  api<void>(`/api/admin/users/${encodeURIComponent(id)}/quota`, {
    method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ quota_bytes }),
  })
export const getPath = (id: string) =>
  api<PathItem[]>(`/api/files/${encodeURIComponent(id)}/path`)
export const listFolders = () => api<FileInfo[]>('/api/folders')
export const createFolder = (name: string, parentId: string | null) =>
  jsonPost<FileInfo>('/api/folders', { name, parent_id: parentId })
export const renameFile = (id: string, name: string) =>
  api<FileInfo>(`/api/files/${encodeURIComponent(id)}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ name }),
  })
export const moveFile = (id: string, parentId: string | null) =>
  jsonPost<FileInfo>(`/api/files/${encodeURIComponent(id)}/move`, { parent_id: parentId })
export const deleteFile = (id: string) =>
  api<void>(`/api/files/${encodeURIComponent(id)}`, { method: 'DELETE' })

export interface UsageInfo {
  used_bytes: number
  disk_total_bytes: number
  disk_free_bytes: number
  live_bytes?: number
  trash_bytes?: number
  thumbs_bytes?: number
  quota_bytes?: number | null
  min_free_bytes?: number
  low_disk?: boolean
}
export interface TestRestoreResult {
  ok: boolean
  checked: number
  files_verified: number
  source_unchanged: boolean
  temp_cleaned: boolean
}
export const testRestoreBackup = () =>
  jsonPost<TestRestoreResult>('/api/backup/test-restore', {})
export const getUsage = () => api<UsageInfo>('/api/usage')
export interface HealthInfo {
  status: string
  db: string
  uptime_seconds?: number
  last_backup_at?: string | null
  backup_stale?: boolean
  backup_age_days?: number | null
  disk_total_bytes: number
  disk_free_bytes: number
}
export interface ScheduleBackupResult {
  command: string
  created: boolean
  task_name: string
  same_disk?: boolean
}
export const scheduleBackup = (body: {
  destination: string
  frequency: string
  keep: number
  time?: string
  confirm: boolean
}) => jsonPost<ScheduleBackupResult>('/api/backup/schedule', body)
export interface ExportFolderResult {
  export_id: string
  path: string
  files: number
}
export const exportFolder = (id: string) =>
  jsonPost<ExportFolderResult>(`/api/files/${encodeURIComponent(id)}/export-folder`, {})
export const getHealth = () => api<HealthInfo>('/api/health')

export interface DailySummary {
  recent: FileInfo[]
  favorites: FileInfo[]
  duplicates: DuplicateGroup[]
}
export const getDailySummary = () => api<DailySummary>('/api/daily')

export interface FileVersion {
  id: string
  version_no: number
  size: number
  sha256: string
  created_at: string
}
export const saveTextContent = (id: string, content: string) =>
  api<FileInfo>(`/api/files/${encodeURIComponent(id)}/content`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ content }),
  })
export const listFileVersions = (id: string) =>
  api<FileVersion[]>(`/api/files/${encodeURIComponent(id)}/versions`)
export const restoreFileVersion = (fileId: string, versionId: string) =>
  api<FileInfo>(`/api/files/${encodeURIComponent(fileId)}/versions/${encodeURIComponent(versionId)}/restore`, { method: 'POST' })

// --- Galería de fotos (Parte 2) ---
export interface PhotoInfo extends FileInfo {
  captured_at: string
  month: string
  thumbnail_url: string
}
export interface AlbumInfo {
  id: string
  owner: string
  name: string
  created_at: string
  count: number
  bytes: number
}
export const listPhotos = (opts?: { from?: string; to?: string; kind?: 'image' | 'video' }) => {
  const params = new URLSearchParams()
  if (opts?.from) params.set('from', opts.from)
  if (opts?.to) params.set('to', opts.to)
  if (opts?.kind) params.set('kind', opts.kind)
  const suffix = params.toString() ? `?${params}` : ''
  return api<PhotoInfo[]>(`/api/photos${suffix}`)
}
export const listAlbums = () => api<AlbumInfo[]>('/api/albums')
export const createAlbum = (name: string) => jsonPost<AlbumInfo>('/api/albums', { name })
export const deleteAlbum = (id: string) => api<void>(`/api/albums/${encodeURIComponent(id)}`, { method: 'DELETE' })
export const listAlbumPhotos = (id: string) => api<PhotoInfo[]>(`/api/albums/${encodeURIComponent(id)}/photos`)
export const addAlbumItems = (id: string, file_ids: string[]) =>
  jsonPost<{ added: number }>(`/api/albums/${encodeURIComponent(id)}/photos`, { file_ids })
export const removeAlbumItem = (albumId: string, fileId: string) =>
  api<void>(`/api/albums/${encodeURIComponent(albumId)}/photos/${encodeURIComponent(fileId)}`, { method: 'DELETE' })
export const getPublicAlbumMeta = (token: string) =>
  api<{ requires_password: boolean; name: string }>(`/api/public/albums/${encodeURIComponent(token)}`)
export const unlockPublicAlbum = (token: string, password: string) =>
  jsonPost<void>(`/api/public/albums/${encodeURIComponent(token)}/unlock`, { password })
export const getPublicAlbumPhotos = (token: string) =>
  api<PhotoInfo[]>(`/api/public/albums/${encodeURIComponent(token)}/photos`)

// --- Papelera (Fase 6) ---
export const listTrash = () => api<FileInfo[]>('/api/trash')
export const restoreFile = (id: string) =>
  api<FileInfo>(`/api/files/${encodeURIComponent(id)}/restore`, { method: 'POST' })
export const permanentDelete = (id: string) =>
  api<void>(`/api/trash/${encodeURIComponent(id)}`, { method: 'DELETE' })
export const emptyTrash = () => api<void>('/api/trash', { method: 'DELETE' })

// --- Enlaces para compartir (Fase 6) ---
export interface ShareInfo {
  id: string
  has_password: boolean
  expires_at?: string | null
  last_used_at?: string | null
  created_at: string
}
export interface CreatedShare {
  id: string
  token: string
  url_path: string
  expires_at?: string | null
}
export interface PublicMeta {
  requires_password: boolean
  name?: string
  size?: number
  mime?: string
}
export const createShare = (
  fileId: string,
  opts: { expires_in_days?: number | null; password?: string },
) => jsonPost<CreatedShare>(`/api/files/${encodeURIComponent(fileId)}/shares`, opts)
export const listShares = (fileId: string) =>
  api<ShareInfo[]>(`/api/files/${encodeURIComponent(fileId)}/shares`)
export const revokeShare = (shareId: string) =>
  api<void>(`/api/shares/${encodeURIComponent(shareId)}`, { method: 'DELETE' })
export const getPublicMeta = (token: string) =>
  api<PublicMeta>(`/api/public/shares/${encodeURIComponent(token)}`)
export const unlockShare = (token: string, password: string) =>
  jsonPost<unknown>(`/api/public/shares/${encodeURIComponent(token)}/unlock`, { password })
export const publicDownloadUrl = (token: string, inline = false) =>
  `/api/public/shares/${encodeURIComponent(token)}/download${inline ? '?inline=1' : ''}`

// --- Carpetas compartidas (v0.1.1) ---
export type FolderShareInfo = ShareInfo
export interface PublicFolderEntry {
  id: string
  name: string
  path: string
  is_dir: boolean
  size: number
  mime?: string | null
  updated_at: string
}
export const createFolderShare = (
  folderId: string,
  opts: { expires_in_days?: number | null; password?: string },
) => jsonPost<CreatedShare>(`/api/files/${encodeURIComponent(folderId)}/folder-share`, opts)
export const listFolderShares = (folderId: string) =>
  api<FolderShareInfo[]>(`/api/files/${encodeURIComponent(folderId)}/folder-shares`)
export const revokeFolderShare = (folderId: string, shareId: string) =>
  api<void>(`/api/files/${encodeURIComponent(folderId)}/folder-shares/${encodeURIComponent(shareId)}`, { method: 'DELETE' })
export const getPublicFolderMeta = (token: string) =>
  api<{ requires_password: boolean; name: string | null; file_count: number | null }>(
    `/api/public/folders/${encodeURIComponent(token)}`,
  )
export const unlockPublicFolder = (token: string, password: string) =>
  jsonPost<void>(`/api/public/folders/${encodeURIComponent(token)}/unlock`, { password })
export const getPublicFolderFiles = (token: string) =>
  api<PublicFolderEntry[]>(`/api/public/folders/${encodeURIComponent(token)}/files`)
export const publicFolderDownloadUrl = (token: string, fileId: string) =>
  `/api/public/folders/${encodeURIComponent(token)}/files/${encodeURIComponent(fileId)}`

// --- Favoritos, recientes, duplicados, ajustes (Parte 2) ---
export const toggleFavorite = (id: string) =>
  jsonPost<{ favorite: boolean }>(`/api/files/${encodeURIComponent(id)}/favorite`, {})
export const listFavorites = () => api<FileInfo[]>('/api/favorites')
export const listRecents = (limit = 50) => api<FileInfo[]>(`/api/recents?limit=${limit}`)
export interface DuplicateGroup {
  sha256: string
  size: number
  count: number
  files: FileInfo[]
}
export const listDuplicates = () => api<DuplicateGroup[]>('/api/duplicates')
export interface SessionOut {
  id: string
  created_at: string
  expires_at: string
  current: boolean
}
export interface ActivityOut {
  actor: string
  action: string
  target_name: string
  created_at: string
}
export interface TypeUsage {
  category: string
  count: number
  bytes: number
}
export const changePassword = (current_password: string, new_password: string) =>
  jsonPost<void>('/api/me/password', { current_password, new_password })
export const listSessions = () => api<SessionOut[]>('/api/me/sessions')
export const revokeSession = (id: string) =>
  api<void>(`/api/me/sessions/${encodeURIComponent(id)}`, { method: 'DELETE' })
export const getActivity = (limit = 100) => api<ActivityOut[]>(`/api/activity?limit=${limit}`)
export const getUsageByType = () => api<TypeUsage[]>('/api/usage/by-type')
export interface TeraboxStatus {
  enabled: boolean
  mode: string
  configured?: boolean
  key_ready?: boolean
  token_state?: string
  space?: { total_bytes: number; used_bytes: number; free_bytes: number } | null
  synced_files?: number
  moved_files?: number
  pending_files?: number
  error_files?: number
  queued?: number
}
export const getTeraboxStatus = () => api<TeraboxStatus>('/api/settings/terabox')
export const resyncTerabox = () => jsonPost<{ queued: number }>('/api/terabox/resync', {})
export const restoreFromTerabox = () => jsonPost<{ queued: number }>('/api/terabox/restore', {})

export const zipUrl = (id: string) => `/api/files/${encodeURIComponent(id)}/download-zip`
export const thumbnailUrl = (id: string) => `/api/files/${encodeURIComponent(id)}/thumbnail`

export const downloadUrl = (id: string, inline = false) =>
  `/api/files/${encodeURIComponent(id)}/download${inline ? '?inline=1' : ''}`

// ---------------------------------------------------------------------------
// Subidas reanudables por trozos (Fase 4).
// El servidor guarda los trozos recibidos; si se corta la conexión (o se
// recarga la página), la sesión y el propio archivo quedan persistidos
// (localStorage + IndexedDB) y la subida sigue por donde iba, con
// reintentos automáticos con backoff en cada trozo.
// ---------------------------------------------------------------------------

export interface UploadState {
  upload_id: string
  size: number
  chunk_size: number
  received: number[]
  missing: number[]
  complete: boolean
}

interface StoredSession {
  uploadId: string
  fingerprint: string
  name: string
  size: number
  parentId: string | null
  chunkSize: number
}

const LS_KEY = 'midrive.pendingUploads.v1'

function loadSessions(): StoredSession[] {
  try {
    const raw = localStorage.getItem(LS_KEY)
    const parsed = raw ? (JSON.parse(raw) as StoredSession[]) : []
    return Array.isArray(parsed) ? parsed : []
  } catch {
    return []
  }
}

function saveSessions(list: StoredSession[]) {
  try {
    localStorage.setItem(LS_KEY, JSON.stringify(list))
  } catch {
    /* sin espacio: la subida sigue, solo que no sobrevivirá a recargar */
  }
}

function fingerprint(file: File, parentId: string | null): string {
  return `${file.name}:${file.size}:${file.lastModified}:${parentId ?? ''}`
}

// IndexedDB mínimo para guardar el Blob del archivo pendiente.
const IDB_NAME = 'midrive-uploads'
function openIdb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(IDB_NAME, 1)
    req.onupgradeneeded = () => req.result.createObjectStore('files')
    req.onsuccess = () => resolve(req.result)
    req.onerror = () => reject(req.error)
  })
}
async function idbPut(key: string, blob: Blob): Promise<void> {
  const db = await openIdb()
  await new Promise<void>((resolve, reject) => {
    const tx = db.transaction('files', 'readwrite')
    tx.objectStore('files').put(blob, key)
    tx.oncomplete = () => resolve()
    tx.onerror = () => reject(tx.error)
  })
  db.close()
}
async function idbGet(key: string): Promise<Blob | undefined> {
  const db = await openIdb()
  const got = await new Promise<Blob | undefined>((resolve, reject) => {
    const tx = db.transaction('files', 'readonly')
    const req = tx.objectStore('files').get(key)
    req.onsuccess = () => resolve(req.result as Blob | undefined)
    req.onerror = () => reject(req.error)
  })
  db.close()
  return got
}
async function idbDelete(key: string): Promise<void> {
  const db = await openIdb()
  await new Promise<void>((resolve, reject) => {
    const tx = db.transaction('files', 'readwrite')
    tx.objectStore('files').delete(key)
    tx.oncomplete = () => resolve()
    tx.onerror = () => reject(tx.error)
  })
  db.close()
}

export async function forgetUpload(uploadId: string): Promise<void> {
  saveSessions(loadSessions().filter((s) => s.uploadId !== uploadId))
  await idbDelete(uploadId).catch(() => {})
}

export async function cancelUpload(uploadId: string): Promise<void> {
  try {
    await api<void>(`/api/uploads/${encodeURIComponent(uploadId)}`, { method: 'DELETE' })
  } catch {
    /* aunque el servidor ya no la tenga, se olvida en local */
  }
  await forgetUpload(uploadId)
}

/** Sesiones pendientes con su archivo recuperado de IndexedDB (para reanudar). */
export async function listStoredUploads(): Promise<{ session: StoredSession; file: File }[]> {
  const out: { session: StoredSession; file: File }[] = []
  for (const s of loadSessions()) {
    const blob = await idbGet(s.uploadId).catch(() => undefined)
    if (blob) out.push({ session: s, file: new File([blob], s.name, { type: blob.type }) })
  }
  return out
}

const initUpload = (file: File, parentId: string | null) =>
  jsonPost<UploadState>('/api/uploads', {
    name: file.name,
    size: file.size,
    mime: file.type || undefined,
    parent_id: parentId,
  })
const getUploadState = (id: string) =>
  api<UploadState>(`/api/uploads/${encodeURIComponent(id)}`)
const finishUpload = (id: string) =>
  api<FileInfo>(`/api/uploads/${encodeURIComponent(id)}/finish`, { method: 'POST' })

function putChunkXhr(
  uploadId: string,
  index: number,
  slice: Blob,
  onProgress: (loaded: number) => void,
): Promise<void> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest()
    xhr.open('PUT', `/api/uploads/${encodeURIComponent(uploadId)}/chunks/${index}`)
    xhr.withCredentials = true
    xhr.setRequestHeader('Content-Type', 'application/octet-stream')
    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable) onProgress(e.loaded)
    }
    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) resolve()
      else reject(new ApiError(xhr.status, `Trozo ${index} rechazado (${xhr.status})`))
    }
    xhr.onerror = () => reject(new ApiError(0, 'Error de red subiendo un trozo'))
    xhr.send(slice)
  })
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))

async function putChunkWithRetry(
  uploadId: string,
  index: number,
  slice: Blob,
  onProgress: (loaded: number) => void,
): Promise<void> {
  let delay = 800
  for (let attempt = 1; attempt <= 6; attempt++) {
    try {
      await putChunkXhr(uploadId, index, slice, onProgress)
      return
    } catch (err) {
      // Un 4xx del servidor no se arregla reintentando (salvo 401/429).
      if (err instanceof ApiError && err.status >= 400 && err.status < 500 && ![401, 429].includes(err.status)) {
        throw err
      }
      if (attempt === 6) throw err
      await sleep(delay)
      delay = Math.min(delay * 2, 10_000)
    }
  }
}

export interface UploadCallbacks {
  onProgress: (fraction: number) => void
  onSession?: (uploadId: string) => void
}

/**
 * Sube un archivo por trozos reanudables. Si ya había una sesión para este
 * archivo (mismo nombre/tamaño/fecha/carpeta), sigue desde el estado real
 * del servidor. Devuelve el FileInfo final ya guardado en el Drive.
 */
export async function uploadResumable(
  file: File,
  parentId: string | null,
  cb: UploadCallbacks,
): Promise<FileInfo> {
  const fp = fingerprint(file, parentId)
  let sessions = loadSessions()
  let session = sessions.find((s) => s.fingerprint === fp)

  if (!session) {
    const st = await initUpload(file, parentId)
    session = {
      uploadId: st.upload_id,
      fingerprint: fp,
      name: file.name,
      size: file.size,
      parentId,
      chunkSize: st.chunk_size,
    }
    sessions = [...sessions, session]
    saveSessions(sessions)
    await idbPut(session.uploadId, file).catch(() => {})
  }
  cb.onSession?.(session.uploadId)

  let state: UploadState
  try {
    state = await getUploadState(session.uploadId)
  } catch (err) {
    // La sesión ya no existe en el servidor (reinicio/limpieza): se crea otra.
    if (err instanceof ApiError && err.status === 404) {
      await forgetUpload(session.uploadId)
      return uploadResumable(file, parentId, cb)
    }
    throw err
  }

  const chunkSize = state.chunk_size
  const total = state.size
  const received = new Set(state.received)
  let confirmed = state.received.reduce(
    (acc, i) => acc + Math.min(chunkSize, total - i * chunkSize),
    0,
  )
  cb.onProgress(total === 0 ? 1 : confirmed / total)

  const totalChunks = total === 0 ? 0 : Math.ceil(total / chunkSize)
  for (let idx = 0; idx < totalChunks; idx++) {
    if (received.has(idx)) continue
    const start = idx * chunkSize
    const slice = file.slice(start, Math.min(start + chunkSize, total))
    await putChunkWithRetry(session.uploadId, idx, slice, (loaded) => {
      cb.onProgress(total === 0 ? 1 : (confirmed + loaded) / total)
    })
    confirmed += slice.size
    cb.onProgress(total === 0 ? 1 : confirmed / total)
  }

  const info = await finishUpload(session.uploadId)
  await forgetUpload(session.uploadId)
  return info
}
