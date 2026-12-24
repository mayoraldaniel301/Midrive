import { lazy, Suspense, useEffect, useRef, useState } from 'react'
import {
  ApiError,
  cancelUpload,
  changePassword,
  createFolder,
  createFolderShare,
  createShare,
  deleteFile,
  exportFolder,
  downloadUrl,
  emptyTrash,
  getActivity,
  getConfig,
  getHealth,
  getMe,
  getPath,
  getUsage,
  getTeraboxStatus,
  get2faStatus,
  getIntegrityStatus,
  getUsageByType,
  disable2fa,
  enable2fa,
  regenRecovery,
  runIntegrityCheck,
  setup2fa,
  listDuplicates,
  listFavorites,
  listFolder,
  listFolders,
  listRecents,
  listSessions,
  listFolderShares,
  listShares,
  listStoredUploads,
  listTrash,
  login,
  login2fa,
  logout,
  moveFile,
  permanentDelete,
  register,
  renameFile,
  resyncTerabox,
  restoreFile,
  restoreFromTerabox,
  revokeSession,
  revokeFolderShare,
  revokeShare,
  searchFiles,
  thumbnailUrl,
  toggleFavorite,
  advancedSearch,
  updateMetadata,
  uploadResumable,
  zipUrl,
  type ActivityOut,
  type CreatedShare,
  type DuplicateGroup,
  type FileInfo,
  type SessionOut,
  type ShareInfo,
  type TeraboxStatus,
  type TypeUsage,
  type UsageInfo,
  type UserInfo,
} from './api'
import {
  clearOffline,
  listOffline,
  offlineKey,
  offlineUsage,
  removeOfflineEntry,
  requestPersistentStorage,
  saveOfflineEntry,
  type OfflineEntry,
} from './offlineStore'
import OfflineView from './OfflineView'
import GalleryView from './GalleryView'
import DailyView from './DailyView'
import TextEditor from './TextEditor'
import AdminView from './AdminView'
import SharePage from './SharePage'
import AlbumSharePage from './AlbumSharePage'
import FolderSharePage from './FolderSharePage'
const PreviewBody = lazy(() => import('./PreviewBody'))
const LazySettingsView = lazy(() => import('./SettingsView'))
const LazyTrashView = lazy(() => import('./TrashView'))
const LazyVirtualizedItems = lazy(() => import('./VirtualizedItems'))
import { Button as ArcButton } from '@/components/arc/button/button'
import { Skeleton } from '@/components/arc/skeleton/skeleton'
import { Tabs, TabsList, TabsTrigger } from '@/components/arc/tabs/tabs'
import { Dialog, DialogContent } from '@/components/arc/dialog/dialog'
import { BottomSheet } from '@/components/arc/bottom-sheet/bottom-sheet'
import { Select } from '@/components/arc/select/select'
import ArcToast from '@/components/arc/toast/toast'
import {
  CameraIcon,
  CheckIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  ClockIcon,
  DigitsIcon,
  DotsIcon,
  EmptyArt,
  EyeIcon,
  EyeOffIcon,
  FolderPlusIcon,
  GridIcon,
  HomeIcon,
  ListIcon,
  LockIcon,
  LogoMark,
  LogoutIcon,
  MoonIcon,
  PlusIcon,
  RestoreIcon,
  SantaHat,
  SearchIcon,
  SettingsIcon,
  ShareIcon,
  StarIcon,
  SunIcon,
  TrashIcon,
  UserIcon,
  iconFor,
} from './icons'
import {
  loadSeasonPref,
  resolveSeason,
  SEASON_LABELS,
  type SeasonPref,
} from './season'

type ViewMode = 'grid' | 'list'
type AnimPref = 'full' | 'reduced' | 'off'
type Theme = 'light' | 'dark'

interface Crumb {
  id: string | null
  name: string
}
const ROOT_CRUMB: Crumb = { id: null, name: 'Mi Drive' }

interface UploadEntry {
  key: number
  name: string
  file: File
  parentId: string | null
  uploadId?: string
  progress: number
  status: 'uploading' | 'done' | 'failed'
}

type ModalState =
  | { type: 'rename'; item: FileInfo }
  | { type: 'newFolder' }
  | { type: 'delete'; item: FileInfo }
  | { type: 'deletePermanent'; item: FileInfo }
  | { type: 'emptyTrash' }
  | { type: 'move'; item: FileInfo }
  | { type: 'bulkMove'; ids: string[] }
  | { type: 'deleteMany'; ids: string[] }
  | { type: 'share'; item: FileInfo }
  | { type: 'shareFolder'; item: FileInfo }
  | { type: 'shareMany'; items: FileInfo[] }

type Section = 'daily' | 'files' | 'photos' | 'trash' | 'favorites' | 'recents' | 'duplicates' | 'offline' | 'settings' | 'admin'
type SortMode = 'name' | 'date' | 'size' | 'type'
type FilterType = 'all' | 'imagen' | 'video' | 'audio' | 'documento' | 'otros'

function categoryOfClient(item: FileInfo): Exclude<FilterType, 'all'> {
  const mime = item.mime ?? ''
  if (mime.startsWith('image/')) return 'imagen'
  if (mime.startsWith('video/')) return 'video'
  if (mime.startsWith('audio/')) return 'audio'
  const ext = item.name.split('.').pop()?.toLowerCase() ?? ''
  const docs = ['pdf', 'doc', 'docx', 'xls', 'xlsx', 'ppt', 'pptx', 'txt', 'md', 'csv', 'rtf', 'odt', 'ods', 'odp']
  if (mime.startsWith('text/') || docs.includes(ext)) return 'documento'
  return 'otros'
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  const units = ['KB', 'MB', 'GB', 'TB']
  let v = bytes / 1024
  let i = 0
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024
    i++
  }
  return `${v.toFixed(1)} ${units[i]}`
}

function formatDate(iso: string): string {
  const d = new Date(iso)
  return Number.isNaN(d.getTime()) ? '' : d.toLocaleDateString()
}

type PreviewKind = 'image' | 'video' | 'audio' | 'pdf' | 'text' | 'other'

function previewKind(item: FileInfo): PreviewKind {
  const mime = item.mime ?? ''
  const ext = item.name.split('.').pop()?.toLowerCase() ?? ''
  if (mime.startsWith('image/')) return 'image'
  if (mime.startsWith('video/')) return 'video'
  if (mime.startsWith('audio/')) return 'audio'
  if (mime === 'application/pdf' || ext === 'pdf') return 'pdf'
  const textExts = ['txt', 'md', 'json', 'log', 'csv', 'xml', 'html', 'htm', 'js', 'ts', 'py', 'rs', 'css', 'ini', 'toml']
  if (mime.startsWith('text/') || textExts.includes(ext)) return 'text'
  return 'other'
}

function isEditableText(item: FileInfo): boolean {
  const name = item.name.toLowerCase()
  return previewKind(item) === 'text' && (name.endsWith('.txt') || name.endsWith('.md') || (item.mime ?? '').startsWith('text/'))
}

function folderDepth(f: FileInfo, byId: Map<string, FileInfo>): number {
  let depth = 0
  let cur: FileInfo | undefined = f
  const seen = new Set<string>()
  while (cur?.parent_id && !seen.has(cur.id)) {
    seen.add(cur.id)
    const parent: FileInfo | undefined = byId.get(cur.parent_id)
    if (!parent) break
    depth++
    cur = parent
  }
  return depth
}

// ---------------------------------------------------------------------------
// Pantalla de acceso
// ---------------------------------------------------------------------------

function passwordScore(pw: string): number {
  if (!pw) return 0
  let s = 0
  if (pw.length >= 8) s++
  if (pw.length >= 12) s++
  if (/[a-z]/.test(pw) && /[A-Z]/.test(pw)) s++
  if (/\d/.test(pw)) s++
  if (/[^A-Za-z0-9]/.test(pw)) s++
  return Math.min(s, 4)
}
const PW_LABELS = ['', 'Muy débil', 'Débil', 'Buena', 'Muy fuerte']

function LogoWithHat({ season, size = 40 }: { season: string; size?: number }) {
  return (
    <span className="logo-wrap">
      <LogoMark size={size} />
      {season === 'navidad' && <SantaHat className="logo-hat" />}
    </span>
  )
}

function LoginScreen({
  allowRegistration,
  onAuthed,
  season,
}: {
  allowRegistration: boolean
  onAuthed: (u: UserInfo) => void
  season: string
}) {
  const [mode, setMode] = useState<'login' | 'register'>('login')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [challengeToken, setChallengeToken] = useState<string | null>(null)
  const [code2fa, setCode2fa] = useState('')
  const [showPw, setShowPw] = useState(false)
  const [regPassword, setRegPassword] = useState('')
  const [lockLeft, setLockLeft] = useState(0)
  const [shake, setShake] = useState(false)
  const [leaving, setLeaving] = useState(false)
  const shakeTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const locked = lockLeft > 0
  const score = passwordScore(regPassword)

  // Cuenta atrás del bloqueo por demasiados intentos (Retry-After del servidor).
  useEffect(() => {
    if (lockLeft <= 0) return
    const t = setTimeout(() => setLockLeft((s) => Math.max(0, s - 1)), 1000)
    return () => clearTimeout(t)
  }, [lockLeft])

  function fail(message: string, retryAfter?: number) {
    setError(message)
    setShake(true)
    if (shakeTimer.current) clearTimeout(shakeTimer.current)
    shakeTimer.current = setTimeout(() => setShake(false), 480)
    if (retryAfter) setLockLeft(retryAfter)
  }

  async function submit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault()
    if (locked || busy) return
    setError('')
    setBusy(true)
    const data = new FormData(e.currentTarget)
    const username = String(data.get('username') ?? '')
    const password = mode === 'register' ? regPassword : String(data.get('password') ?? '')
    try {
      const res = mode === 'login'
        ? await login(username, password)
        : await register(username, password)
      if ('requires_2fa' in res && res.requires_2fa) {
        setChallengeToken(res.challenge_token)
        setBusy(false)
        return
      }
      const user = res as UserInfo
      // Salida animada hacia la app (sin animación si el sistema pide calma).
      setLeaving(true)
      const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false
      setTimeout(() => onAuthed(user), reduced ? 0 : 380)
    } catch (err) {
      fail(
        err instanceof ApiError ? err.message : 'Algo salió mal, inténtalo de nuevo',
        err instanceof ApiError ? err.retryAfter : undefined,
      )
      setBusy(false)
    }
  }

  const visual = (
    <div className="login-visual" aria-hidden="true">
      <div className="login-visual-inner">
        <LogoWithHat season={season} size={76} />
        <p className="login-visual-title">MiDrive</p>
        <p className="login-visual-slogan">Tus archivos, en tu SSD</p>
        {season === 'navidad' && <p className="login-visual-greeting">¡Feliz Navidad!</p>}
        <ul className="login-visual-points">
          <li><CheckIcon /> Sin nubes de terceros</li>
          <li><CheckIcon /> Solo por tu Tailscale privado</li>
          <li><CheckIcon /> Tu disco, tus reglas</li>
        </ul>
      </div>
    </div>
  )

  const passwordField = (id: string, label: string, autoComplete: string, controlled: boolean) => (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <div className="field-control">
        <LockIcon />
        <input
          id={id}
          name="password"
          type={showPw ? 'text' : 'password'}
          required
          disabled={locked}
          autoComplete={autoComplete}
          {...(controlled
            ? {
                value: regPassword,
                onChange: (e: React.ChangeEvent<HTMLInputElement>) => setRegPassword(e.target.value),
              }
            : {})}
        />
        <button
          type="button"
          className="password-toggle"
          aria-label={showPw ? 'Ocultar contraseña' : 'Mostrar contraseña'}
          aria-pressed={showPw}
          disabled={locked}
          onClick={() => setShowPw((s) => !s)}
        >
          {showPw ? <EyeOffIcon /> : <EyeIcon />}
        </button>
      </div>
    </div>
  )

  const statusBlocks = (
    <>
      {error && !locked && (
        <p className="error-text" role="alert">{error}</p>
      )}
      {locked && (
        <p className="lockout-box" role="alert">
          Demasiados intentos. Podrás volver a intentarlo en {lockLeft} s.
        </p>
      )}
    </>
  )

  async function submitCode(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault()
    if (!challengeToken || locked || busy) return
    setError('')
    setBusy(true)
    try {
      const user = await login2fa(challengeToken, code2fa)
      setLeaving(true)
      const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false
      setTimeout(() => onAuthed(user), reduced ? 0 : 380)
    } catch (err) {
      fail(
        err instanceof ApiError ? err.message : 'Código incorrecto',
        err instanceof ApiError ? err.retryAfter : undefined,
      )
      setBusy(false)
    }
  }

  if (challengeToken) {
    return (
      <main className={`login-screen${leaving ? ' leaving' : ''}`}>
        {visual}
        <div className="login-form-side">
          <form className={`login-card${shake ? ' shake' : ''}`} onSubmit={submitCode} autoComplete="on">
            <h1 className="login-logo"><LogoWithHat season={season} />MiDrive</h1>
            <p className="login-sub">Código de verificación</p>
            <p className="confirm-text" style={{ textAlign: 'center' }}>
              Introduce el código de tu app autenticadora o uno de tus códigos de recuperación.
            </p>
            <div className="field">
              <label htmlFor="login-2fa-code">Código</label>
              <div className="field-control">
                <LockIcon />
                <input
                  id="login-2fa-code"
                  type="text"
                  required
                  disabled={locked}
                  autoComplete="one-time-code"
                  inputMode="numeric"
                  autoCapitalize="none"
                  autoCorrect="off"
                  value={code2fa}
                  onChange={(e) => setCode2fa(e.target.value)}
                />
              </div>
            </div>
            {statusBlocks}
            <ArcButton type="submit" size="lg" loading={busy} disabled={busy || locked} className="w-full">
              Verificar
            </ArcButton>
            <p className="login-alt">
              <button
                className="link-btn"
                type="button"
                onClick={() => {
                  setChallengeToken(null)
                  setCode2fa('')
                  setError('')
                }}
              >
                Atrás
              </button>
            </p>
          </form>
        </div>
      </main>
    )
  }

  if (mode === 'register') {
    return (
      <main className={`login-screen${leaving ? ' leaving' : ''}`}>
        {visual}
        <div className="login-form-side">
          <form className={`login-card${shake ? ' shake' : ''}`} onSubmit={submit} autoComplete="on" noValidate={false}>
            <h1 className="login-logo"><LogoWithHat season={season} />MiDrive</h1>
            <p className="login-sub">Crear tu cuenta</p>
            <div className="field">
              <label htmlFor="register-username">Usuario</label>
              <div className="field-control">
                <UserIcon />
                <input id="register-username" name="username" type="text" required disabled={locked} autoComplete="username" autoCapitalize="none" autoCorrect="off" />
              </div>
            </div>
            {passwordField('register-password', 'Contraseña (mínimo 8 caracteres)', 'new-password', true)}
            {regPassword && (
              <div className="pw-meter" data-score={score}>
                <div className="pw-bar" role="progressbar" aria-valuenow={score} aria-valuemin={0} aria-valuemax={4} aria-label={`Fuerza de la contraseña: ${PW_LABELS[score]}`}>
                  {[0, 1, 2, 3].map((i) => (
                    <span key={i} className={i < score ? 'on' : ''} />
                  ))}
                </div>
                <span className="pw-label" aria-live="polite">Contraseña {PW_LABELS[score].toLowerCase()}</span>
              </div>
            )}
            {statusBlocks}
            <ArcButton type="submit" size="lg" loading={busy} disabled={busy || locked} className="w-full">
              Crear cuenta
            </ArcButton>
            <p className="login-alt">
              <span>¿Ya tienes cuenta? </span>
              <button className="link-btn" type="button" onClick={() => { setMode('login'); setError('') }}>
                Entrar
              </button>
            </p>
          </form>
        </div>
      </main>
    )
  }

  return (
    <main className={`login-screen${leaving ? ' leaving' : ''}`}>
      {visual}
      <div className="login-form-side">
        <form className={`login-card${shake ? ' shake' : ''}`} onSubmit={submit} autoComplete="on">
          <h1 className="login-logo"><LogoWithHat season={season} />MiDrive</h1>
          <p className="login-sub">Tu nube personal</p>
          <div className="field">
            <label htmlFor="login-username">Usuario</label>
            <div className="field-control">
              <UserIcon />
              <input id="login-username" name="username" type="text" required disabled={locked} autoComplete="username" autoCapitalize="none" autoCorrect="off" />
            </div>
          </div>
          {passwordField('login-password', 'Contraseña', 'current-password', false)}
          {statusBlocks}
          <ArcButton type="submit" size="lg" loading={busy} disabled={busy || locked} className="w-full">
            Entrar
          </ArcButton>
          {allowRegistration && (
            <p className="login-alt">
              <span>¿Sin cuenta? </span>
              <button className="link-btn" type="button" onClick={() => { setMode('register'); setError('') }}>
                Registrarse
              </button>
            </p>
          )}
        </form>
      </div>
    </main>
  )
}

// ---------------------------------------------------------------------------
// Fila/tarjeta de un archivo (nombre SIEMPRE como texto de React: escapado)
// ---------------------------------------------------------------------------

function ItemRow({
  item,
  index,
  listMode,
  metaOverride,
  selected,
  onToggleSelect,
  onOpen,
  onMenu,
  onMoveDrop,
  leaving,
}: {
  item: FileInfo
  index: number
  listMode: boolean
  metaOverride?: string
  selected?: boolean
  onToggleSelect?: (id: string) => void
  onOpen: (item: FileInfo, x: number, y: number) => void
  onMenu: (item: FileInfo, x: number, y: number) => void
  onMoveDrop?: (source: FileInfo, target: FileInfo) => void
  leaving?: boolean
}) {
  const pressTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const pressStart = useRef({ x: 0, y: 0 })
  const suppressClick = useRef(false)
  const [thumbErr, setThumbErr] = useState(false)
  const icon = iconFor(item)
  // Miniatura real para imágenes/vídeos (vía download ?inline=1, con Range
  // en el servidor para el primer frame del vídeo). Si falla, icono.
  const mime = item.mime ?? ''
  const showThumb =
    !thumbErr && !item.is_dir && (mime.startsWith('image/') || mime.startsWith('video/'))
  const meta =
    metaOverride ??
    (item.is_dir ? 'Carpeta' : `${formatSize(item.size)} · ${formatDate(item.created_at)}`)

  function clearPress() {
    if (pressTimer.current) {
      clearTimeout(pressTimer.current)
      pressTimer.current = null
    }
  }

  return (
    <div
      className={`item${selected ? ' selected' : ''}${leaving ? ' leaving' : ''}`}
      role="button"
      tabIndex={0}
      aria-selected={selected || undefined}
      draggable={!!onMoveDrop}
      onDragStart={(e) => {
        e.dataTransfer.setData('application/x-midrive-file', item.id)
        e.dataTransfer.effectAllowed = 'move'
      }}
      onDragOver={(e) => {
        if (item.is_dir && e.dataTransfer.types.includes('application/x-midrive-file')) {
          e.preventDefault()
          e.dataTransfer.dropEffect = 'move'
        }
      }}
      onDrop={(e) => {
        e.preventDefault()
        const source = e.dataTransfer.getData('application/x-midrive-file')
        if (source && item.is_dir && source !== item.id && onMoveDrop) {
          onMoveDrop({ ...item, id: source }, item)
        }
      }}
      style={{ animationDelay: `${Math.min(index, 14) * 35}ms` }}
      onClick={(e) => {
        if (suppressClick.current) {
          suppressClick.current = false
          return
        }
        if ((e.ctrlKey || e.metaKey) && onToggleSelect) {
          onToggleSelect(item.id)
          return
        }
        onOpen(item, e.clientX, e.clientY)
      }}
      onContextMenu={(e) => {
        e.preventDefault()
        onMenu(item, e.clientX, e.clientY)
      }}
      // Pulsación larga (móvil): abre el mismo menú que el botón de puntos.
      onPointerDown={(e) => {
        pressStart.current = { x: e.clientX, y: e.clientY }
        clearPress()
        pressTimer.current = setTimeout(() => {
          suppressClick.current = true
          onMenu(item, e.clientX, e.clientY)
        }, 550)
      }}
      onPointerMove={(e) => {
        const dx = e.clientX - pressStart.current.x
        const dy = e.clientY - pressStart.current.y
        if (dx * dx + dy * dy > 100) clearPress()
      }}
      onPointerUp={clearPress}
      onPointerCancel={clearPress}
      onPointerLeave={clearPress}
      onKeyDown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault()
          onOpen(item, window.innerWidth / 2, window.innerHeight / 3)
        }
      }}
    >
      {onToggleSelect && (
        <button
          type="button"
          className={`item-check${selected ? ' on' : ''}`}
          aria-label={selected ? 'Quitar de la selección' : 'Seleccionar'}
          aria-pressed={!!selected}
          onClick={(e) => {
            e.stopPropagation()
            onToggleSelect(item.id)
          }}
        >
          {selected && <CheckIcon />}
        </button>
      )}
      {showThumb ? (
        <span className="item-media">
          {mime.startsWith('image/') ? (
            <img
              loading="lazy"
              src={thumbnailUrl(item.id)}
              alt=""
              onError={() => setThumbErr(true)}
            />
          ) : (
            <video
              muted
              playsInline
              preload="metadata"
              src={`${downloadUrl(item.id, true)}#t=0.1`}
              onError={() => setThumbErr(true)}
            />
          )}
        </span>
      ) : (
        <span className="item-icon" style={{ color: icon.color }} title={icon.label}>{icon.node}</span>
      )}
      <span className="item-main">
        <span className="item-name" title={item.name}>{item.name}</span>
        {listMode && <span className="item-meta">{meta}</span>}
        {item.cloud_state && (
          <span className={`cloud-badge ${item.cloud_state}`}>
            {
              {
                synced: 'Sincronizado',
                moved: 'En la nube',
                pending: 'Pendiente',
                error: 'Error nube',
              }[item.cloud_state] ?? item.cloud_state
            }
          </span>
        )}
      </span>
      <button
        className="item-dots"
        type="button"
        aria-label={`Opciones de ${item.name}`}
        onClick={(e) => {
          e.stopPropagation()
          const r = (e.currentTarget as HTMLButtonElement).getBoundingClientRect()
          onMenu(item, r.left, r.bottom)
        }}
      >
        <DotsIcon />
      </button>
    </div>
  )
}

// ---------------------------------------------------------------------------
// Aplicación principal
// ---------------------------------------------------------------------------

export default function App() {
  // Tema claro/oscuro/automático (recordado) y vista (recordada).
  const [themePref, setThemePref] = useState<'light' | 'dark' | 'system'>(() => {
    const p = localStorage.getItem('midrive.themePref')
    if (p === 'light' || p === 'dark' || p === 'system') return p
    const legacy = localStorage.getItem('midrive.theme')
    if (legacy === 'dark' || legacy === 'light') return legacy
    return 'system'
  })
  const [systemDark, setSystemDark] = useState(
    () => window.matchMedia?.('(prefers-color-scheme: dark)').matches ?? false,
  )
  const theme: Theme = themePref === 'system' ? (systemDark ? 'dark' : 'light') : themePref
  const [seasonPref, setSeasonPref] = useState<SeasonPref>(() => loadSeasonPref())
  const resolvedSeason = resolveSeason(seasonPref)
  const [viewMode, setViewMode] = useState<ViewMode>(() =>
    localStorage.getItem('midrive.view') === 'list' ? 'list' : 'grid',
  )
  const [density, setDensity] = useState<'comfortable' | 'compact'>(() =>
    localStorage.getItem('midrive.density') === 'compact' ? 'compact' : 'comfortable',
  )
  const [animPref, setAnimPref] = useState<AnimPref>(() => {
    const v = localStorage.getItem('midrive.animPref')
    return v === 'reduced' || v === 'off' ? v : 'full'
  })
  const [onboardingOpen, setOnboardingOpen] = useState(false)

  const [authChecked, setAuthChecked] = useState(false)
  const [user, setUser] = useState<UserInfo | null>(null)
  const [allowRegistration, setAllowRegistration] = useState(false)

  const [stack, setStack] = useState<Crumb[]>([ROOT_CRUMB])
  const [currentId, setCurrentId] = useState<string | null>(null)
  const [items, setItems] = useState<FileInfo[]>([])
  const [query, setQuery] = useState('')
  const [searchResults, setSearchResults] = useState<FileInfo[] | null>(null)
  const [selectedIds, setSelectedIds] = useState<string[]>([])
  const [leavingIds, setLeavingIds] = useState<string[]>([])
  const [dupGroups, setDupGroups] = useState<DuplicateGroup[]>([])
  const [sessionsList, setSessionsList] = useState<SessionOut[]>([])
  const [activityList, setActivityList] = useState<ActivityOut[]>([])
  const [byTypeList, setByTypeList] = useState<TypeUsage[]>([])
  const [tbStatus, setTbStatus] = useState<TeraboxStatus | null>(null)
  const [twofaStatus, setTwofaStatus] = useState<{ enabled: boolean; pending: boolean } | null>(null)
  const [setupPw, setSetupPw] = useState('')
  const [setupData, setSetupData] = useState<{ secret: string; otpauth_url: string; recovery_codes: string[] } | null>(null)
  const [qrSrc, setQrSrc] = useState('')
  const [enableCodeVal, setEnableCodeVal] = useState('')
  const [regenPw, setRegenPw] = useState('')
  const [newCodes, setNewCodes] = useState<string[] | null>(null)
  const [disPw, setDisPw] = useState('')
  const [disCode, setDisCode] = useState('')
  const [integrityStatus, setIntegrityStatus] = useState<import('./api').IntegrityStatus | null>(null)
  const [offlineEntries, setOfflineEntries] = useState<OfflineEntry[]>([])
  const [offlineProgress, setOfflineProgress] = useState<number | null>(null)
  const [offlineLimit, setOfflineLimit] = useState(() => {
    const saved = Number(localStorage.getItem('midrive.offlineLimit'))
    return Number.isFinite(saved) && saved >= 50 * 1024 * 1024 ? saved : 512 * 1024 * 1024
  })
  const [health, setHealth] = useState<import('./api').HealthInfo | null>(null)
  const [pwCurrent, setPwCurrent] = useState('')
  const [pwNew, setPwNew] = useState('')
  const [pwRepeat, setPwRepeat] = useState('')
  const [bulkCreated, setBulkCreated] = useState<{ name: string; url_path: string }[]>([])
  const [sortMode, setSortMode] = useState<SortMode>(() =>
    (['name', 'date', 'size', 'type'] as string[]).includes(localStorage.getItem('midrive.sort') ?? '')
      ? (localStorage.getItem('midrive.sort') as SortMode)
      : 'name',
  )
  const [filterType, setFilterType] = useState<FilterType>(() =>
    (['all', 'imagen', 'video', 'audio', 'documento', 'otros'] as string[]).includes(
      localStorage.getItem('midrive.filter') ?? '',
    )
      ? (localStorage.getItem('midrive.filter') as FilterType)
      : 'all',
  )
  const [usage, setUsage] = useState<UsageInfo | null>(null)
  const [loadingFolder, setLoadingFolder] = useState(true)
  const [moreOpen, setMoreOpen] = useState(false)
  const [commandOpen, setCommandOpen] = useState(false)
  const [shortcutHelpOpen, setShortcutHelpOpen] = useState(false)
  const [commandQuery, setCommandQuery] = useState('')
  const [advancedOpen, setAdvancedOpen] = useState(false)
  const [advancedType, setAdvancedType] = useState('')
  const [advancedContent, setAdvancedContent] = useState('')
  const [advancedMin, setAdvancedMin] = useState('')
  const [advancedMax, setAdvancedMax] = useState('')
  const searchInputRef = useRef<HTMLInputElement | null>(null)

  const [section, setSection] = useState<Section>('files')
  const [menu, setMenu] = useState<{ item: FileInfo; x: number; y: number; mode: 'normal' | 'trash' } | null>(null)
  // Compartir (modal)
  const [shareExpiry, setShareExpiry] = useState<string>('never')
  const [sharePassword, setSharePassword] = useState('')
  const [createdShare, setCreatedShare] = useState<CreatedShare | null>(null)
  const [sharesList, setSharesList] = useState<ShareInfo[]>([])
  const [folderSharesList, setFolderSharesList] = useState<ShareInfo[]>([])
  const [publicUrl, setPublicUrl] = useState<string | null>(null)
  const [copied, setCopied] = useState(false)
  // Ruta pública /s/<token> (sin login): token de la URL si existe.
  const shareToken = window.location.pathname.match(/^\/s\/([0-9a-fA-F]+)/)?.[1] ?? null
  const albumShareToken = window.location.pathname.match(/^\/album\/([0-9a-fA-F]+)/)?.[1] ?? null
  const folderShareToken = window.location.pathname.match(/^\/folder\/([0-9a-fA-F]+)/)?.[1] ?? null
  const [modal, setModal] = useState<ModalState | null>(null)
  const [modalText, setModalText] = useState('')
  const [moveTarget, setMoveTarget] = useState<string | null>(null)
  const [allFolders, setAllFolders] = useState<FileInfo[]>([])
  const [preview, setPreview] = useState<FileInfo | null>(null)
  const [editorOpen, setEditorOpen] = useState(false)
  const [previewText, setPreviewText] = useState('')
  const [previewOfflineUrl, setPreviewOfflineUrl] = useState<string | null>(null)
  const [zoom, setZoom] = useState(1)
  const [pan, setPan] = useState({ x: 0, y: 0 })
  const touchRef = useRef<{ x: number; y: number; t: number; dist: number; zoom0: number; lastTap: number } | null>(null)

  const [uploads, setUploads] = useState<UploadEntry[]>([])
  const [dragOver, setDragOver] = useState(false)
  const [toast, setToast] = useState('')
  const [online, setOnline] = useState(navigator.onLine)
  const [swUpdate, setSwUpdate] = useState(false)
  const toastTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const dragCounter = useRef(0)
  const fileInputRef = useRef<HTMLInputElement | null>(null)
  const folderInputRef = useRef<HTMLInputElement | null>(null)
  const cameraInputRef = useRef<HTMLInputElement | null>(null)
  const uploadKeyRef = useRef(0)
  const resumedForUser = useRef<string | null>(null)

  useEffect(() => {
    const mq = window.matchMedia?.('(prefers-color-scheme: dark)')
    if (!mq) return
    const onChange = (e: MediaQueryListEvent) => setSystemDark(e.matches)
    mq.addEventListener('change', onChange)
    return () => mq.removeEventListener('change', onChange)
  }, [])

  useEffect(() => {
    document.documentElement.dataset.theme = theme
    localStorage.setItem('midrive.theme', theme)
    localStorage.setItem('midrive.themePref', themePref)
  }, [theme, themePref])

  useEffect(() => {
    const el = document.documentElement
    if (resolvedSeason) el.dataset.season = resolvedSeason
    else delete el.dataset.season
    localStorage.setItem('midrive.seasonPref', seasonPref)
  }, [seasonPref, resolvedSeason])

  // Pestaña oculta: pausa las animaciones (nieve incluida) para no gastar batería.
  useEffect(() => {
    const onVis = () => {
      document.documentElement.dataset.tabHidden = document.hidden ? 'true' : 'false'
    }
    onVis()
    document.addEventListener('visibilitychange', onVis)
    return () => document.removeEventListener('visibilitychange', onVis)
  }, [])

  useEffect(() => {
    localStorage.setItem('midrive.view', viewMode)
  }, [viewMode])

  useEffect(() => {
    document.documentElement.dataset.density = density
    localStorage.setItem('midrive.density', density)
  }, [density])

  useEffect(() => {
    const prefersReduced = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false
    document.documentElement.dataset.anim = animPref === 'full' && prefersReduced ? 'reduced' : animPref
    localStorage.setItem('midrive.animPref', animPref)
  }, [animPref])

  useEffect(() => {
    if (user && !localStorage.getItem(`midrive.onboarding.v1.${user.id}`)) {
      setOnboardingOpen(true)
    }
  }, [user])

  useEffect(() => {
    localStorage.setItem('midrive.sort', sortMode)
  }, [sortMode])

  useEffect(() => {
    localStorage.setItem('midrive.filter', filterType)
  }, [filterType])

  useEffect(() => {
    localStorage.setItem('midrive.offlineLimit', String(offlineLimit))
  }, [offlineLimit])

  useEffect(() => {
    if (!user) {
      setOfflineEntries([])
      return
    }
    let alive = true
    void listOffline(user.id).then((entries) => {
      if (alive) setOfflineEntries(entries)
    }).catch(() => {})
    return () => {
      alive = false
    }
  }, [user])

  // Conexión / desconexión (pantalla offline) y aviso de nueva versión (PWA).
  useEffect(() => {
    const on = () => {
      setOnline(true)
      window.location.reload()
    }
    const off = () => setOnline(false)
    window.addEventListener('online', on)
    window.addEventListener('offline', off)
    const onUpdate = () => setSwUpdate(true)
    window.addEventListener('midrive-sw-update', onUpdate)
    return () => {
      window.removeEventListener('online', on)
      window.removeEventListener('offline', off)
      window.removeEventListener('midrive-sw-update', onUpdate)
    }
  }, [])

  function applySwUpdate() {
    const w = window as unknown as { __midriveUpdateSW?: (r?: boolean) => Promise<void> }
    void w.__midriveUpdateSW?.(true)
  }

  function showToast(msg: string) {
    setToast(msg)
    if (toastTimer.current) clearTimeout(toastTimer.current)
    toastTimer.current = setTimeout(() => setToast(''), 3500)
  }

  function handleError(err: unknown, fallback = 'Algo salió mal') {
    if (err instanceof ApiError && err.status === 401) {
      setUser(null)
      return
    }
    if (!(err instanceof ApiError)) setOnline(false)
    showToast(err instanceof ApiError ? err.message : fallback)
  }

  // Arranque: ¿quién soy? + ¿registro abierto?
  useEffect(() => {
    if (shareToken || albumShareToken || folderShareToken) {
      // Página pública de enlace: sin sesión que comprobar.
      setAuthChecked(true)
      return
    }
    let alive = true
    getConfig().then((c) => alive && setAllowRegistration(c.allow_registration)).catch(() => {})
    getMe()
      .then((u) => alive && setUser(u))
      .catch((err: unknown) => {
        if (!alive) return
        if (!(err instanceof ApiError)) setOnline(false)
        try {
          const cached = localStorage.getItem('midrive.cachedUser')
          if (cached) setUser(JSON.parse(cached) as UserInfo)
          else setUser(null)
        } catch {
          setUser(null)
        }
      })
      .finally(() => alive && setAuthChecked(true))
    return () => {
      alive = false
    }
  }, [])

  useEffect(() => {
    if (user) localStorage.setItem('midrive.cachedUser', JSON.stringify(user))
  }, [user])

  async function loadFolder(id: string | null) {
    setLoadingFolder(true)
    try {
      setItems(await listFolder(id))
    } catch (err) {
      handleError(err, 'No se pudo cargar la carpeta')
    } finally {
      setLoadingFolder(false)
    }
  }

  function loadUsage() {
    getUsage().then(setUsage).catch(() => {})
  }

  useEffect(() => {
    if (user) {
      setCurrentId(null)
      setStack([ROOT_CRUMB])
      setQuery('')
      setSearchResults(null)
      void loadFolder(null)
      loadUsage()
    }
    // Solo al entrar/salir de sesión.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [user])

  // Buscador (con debounce de 250 ms).
  useEffect(() => {
    if (!user) return
    const q = query.trim()
    if (!q) {
      setSearchResults(null)
      return
    }
    const t = setTimeout(() => {
      searchFiles(q)
        .then(setSearchResults)
        .catch((err: unknown) => handleError(err, 'Error al buscar'))
    }, 250)
    return () => clearTimeout(t)
    // handleError es estable a efectos prácticos.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [query, user])

  // Arrastrar y soltar sobre toda la ventana.
  useEffect(() => {
    if (!user) return
    function onEnter(e: DragEvent) {
      if (e.dataTransfer?.types.includes('Files')) {
        dragCounter.current++
        setDragOver(true)
      }
    }
    function onLeave() {
      dragCounter.current--
      if (dragCounter.current <= 0) setDragOver(false)
    }
    function onOver(e: DragEvent) {
      e.preventDefault()
    }
    function onDrop(e: DragEvent) {
      e.preventDefault()
      dragCounter.current = 0
      setDragOver(false)
      const dt = e.dataTransfer
      if (!dt) return
      void (async () => {
        const items = Array.from(dt.items).filter((i) => i.kind === 'file')
        const entries: { file: File; rel: string }[] = []
        async function collect(entry: FileSystemEntry, base: string): Promise<void> {
          if (entry.isFile) {
            const f = await new Promise<File>((res, rej) => (entry as FileSystemFileEntry).file(res, rej))
            entries.push({ file: f, rel: base ? `${base}/${f.name}` : f.name })
          } else if (entry.isDirectory) {
            const reader = (entry as FileSystemDirectoryEntry).createReader()
            const readAll = async (): Promise<FileSystemEntry[]> => {
              const all: FileSystemEntry[] = []
              const batch = async (): Promise<void> => {
                const got = await new Promise<FileSystemEntry[]>((res, rej) => reader.readEntries(res, rej))
                all.push(...got)
                if (got.length > 0) await batch()
              }
              await batch()
              return all
            }
            const childBase = base ? `${base}/${entry.name}` : entry.name
            for (const child of await readAll()) await collect(child, childBase)
          }
        }
        let hasDir = false
        for (const it of items) {
          const en = it.webkitGetAsEntry?.()
          if (en?.isDirectory) hasDir = true
        }
        if (hasDir) {
          for (const it of items) {
            const en = it.webkitGetAsEntry?.()
            if (en) await collect(en, '')
          }
          if (entries.length > 0) {
            await uploadFolderEntries(entries)
            return
          }
        }
        if (dt.files.length > 0) void enqueueUploads(Array.from(dt.files))
      })()
    }
    window.addEventListener('dragenter', onEnter)
    window.addEventListener('dragleave', onLeave)
    window.addEventListener('dragover', onOver)
    window.addEventListener('drop', onDrop)
    return () => {
      window.removeEventListener('dragenter', onEnter)
      window.removeEventListener('dragleave', onLeave)
      window.removeEventListener('dragover', onOver)
      window.removeEventListener('drop', onDrop)
    }
    // enqueueUploads se redefine en cada render; se usa la última vía closure
    // al montar con `user` ya presente ( currentId se lee a través de refs no:
    // se captura el valor actual al suscribir). Para simplificar, se re-suscribe
    // cuando cambia la carpeta.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [user, currentId, searchResults])

  // Atajos de teclado: Supr (borrar selección), F2 (renombrar), Ctrl+A (seleccionar todo).
  useEffect(() => {
    function onGlobalShortcut(e: KeyboardEvent) {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        setCommandOpen(true)
        setCommandQuery('')
        return
      }
      const target = e.target as HTMLElement | null
      if (e.key === '?' && !target?.closest('input,textarea,select,[contenteditable="true"]')) {
        e.preventDefault()
        setShortcutHelpOpen(true)
      }
    }
    window.addEventListener('keydown', onGlobalShortcut)
    return () => window.removeEventListener('keydown', onGlobalShortcut)
  }, [])

  useEffect(() => {
    function onKeyAction(e: KeyboardEvent) {
      const t = e.target as HTMLElement | null
      if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable)) return
      if (modal || preview || moreOpen) return
      const source = section === 'trash' ? items : (searchResults ?? items)
      const processed = source.filter((i) => filterType === 'all' || i.is_dir || categoryOfClient(i) === filterType)
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') {
        e.preventDefault()
        setSelectedIds(processed.map((i) => i.id))
      } else if (e.key === 'Delete' && selectedIds.length > 0) {
        e.preventDefault()
        setModal({ type: 'deleteMany', ids: [...selectedIds] })
      } else if (e.key === 'F2' && selectedIds.length === 1) {
        e.preventDefault()
        const item = processed.find((i) => i.id === selectedIds[0]) ?? items.find((i) => i.id === selectedIds[0])
        if (item) {
          setModalText(item.name)
          setModal({ type: 'rename', item })
        }
      }
    }
    window.addEventListener('keydown', onKeyAction)
    return () => window.removeEventListener('keydown', onKeyAction)
  }, [items, searchResults, section, filterType, selectedIds, modal, preview, moreOpen])

  // Cerrar menú/modal/vista previa con Escape y al hacer scroll/pulsar fuera.
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === 'Escape') {
        setMenu(null)
        setModal(null)
        setCommandOpen(false)
        setShortcutHelpOpen(false)
        setOnboardingOpen(false)
        closePreview()
      }
    }
    function onPointerDown(e: PointerEvent) {
      const t = e.target as HTMLElement
      if (!t.closest('.context-menu') && !t.closest('.item-dots')) setMenu(null)
    }
    function onScroll() {
      setMenu(null)
    }
    window.addEventListener('keydown', onKey)
    window.addEventListener('pointerdown', onPointerDown)
    window.addEventListener('scroll', onScroll, { passive: true })
    return () => {
      window.removeEventListener('keydown', onKey)
      window.removeEventListener('pointerdown', onPointerDown)
      window.removeEventListener('scroll', onScroll)
    }
  }, [])

  // Zoom/pan se reinician al cambiar de archivo; flechas navegan la vista previa.
  useEffect(() => {
    setZoom(1)
    setPan({ x: 0, y: 0 })
  }, [preview?.id])

  useEffect(() => {
    function onArrows(e: KeyboardEvent) {
      if (!preview) return
      if (e.key !== 'ArrowRight' && e.key !== 'ArrowLeft') return
      const list = (searchResults ?? items).filter((i) => !i.is_dir)
      const idx = list.findIndex((i) => i.id === preview.id)
      if (idx < 0 || list.length < 2) return
      const dir = e.key === 'ArrowRight' ? 1 : -1
      setPreview(list[(idx + dir + list.length) % list.length])
    }
    window.addEventListener('keydown', onArrows)
    return () => window.removeEventListener('keydown', onArrows)
  }, [preview, items, searchResults])

  function goPreview(dir: number) {
    if (!preview) return
    const list = (searchResults ?? items).filter((i) => !i.is_dir)
    const idx = list.findIndex((i) => i.id === preview.id)
    if (idx < 0 || list.length < 2) return
    setPreview(list[(idx + dir + list.length) % list.length])
  }

  // Texto de vista previa cuando es un .txt/.md/…
  useEffect(() => {
    if (previewOfflineUrl) return
    if (!preview || previewKind(preview) !== 'text') {
      setPreviewText('')
      return
    }
    let alive = true
    fetch(downloadUrl(preview.id, true), { credentials: 'same-origin' })
      .then((r) => r.text())
      .then((t) => alive && setPreviewText(t.slice(0, 2_000_000)))
      .catch(() => alive && setPreviewText('(no se pudo leer el archivo)'))
    return () => {
      alive = false
    }
  }, [preview, previewOfflineUrl])

  useEffect(() => {
    return () => {
      if (previewOfflineUrl) URL.revokeObjectURL(previewOfflineUrl)
    }
  }, [previewOfflineUrl])

  function refresh() {
    loadUsage()
    if (section === 'trash') {
      void loadTrash()
      return
    }
    if (section === 'favorites') {
      void loadFavorites()
      return
    }
    if (section === 'recents') {
      void loadRecents()
      return
    }
    if (section === 'duplicates') {
      void loadDuplicates()
      return
    }
    if (section === 'settings') {
      void loadSettings()
      return
    }
    if (searchResults !== null && query.trim()) {
      searchFiles(query.trim())
        .then(setSearchResults)
        .catch((err: unknown) => handleError(err))
    } else {
      void loadFolder(currentId)
    }
  }

  async function runUpload(entry: UploadEntry) {
    setUploads((prev) =>
      prev.map((u) => (u.key === entry.key ? { ...u, status: 'uploading' as const } : u)),
    )
    try {
      const info = await uploadResumable(entry.file, entry.parentId, {
        onProgress: (frac) =>
          setUploads((prev) =>
            prev.map((u) => (u.key === entry.key ? { ...u, progress: Math.round(frac * 100) } : u)),
          ),
        onSession: (uploadId) =>
          setUploads((prev) => prev.map((u) => (u.key === entry.key ? { ...u, uploadId } : u))),
      })
      setUploads((prev) =>
        prev.map((u) => (u.key === entry.key ? { ...u, progress: 100, status: 'done' as const } : u)),
      )
      // Aviso de duplicado: si al subir resulta que ya había otro igual…
      if (info.sha256) {
        try {
          const groups = await listDuplicates()
          const g = groups.find((x) => x.sha256 === info.sha256 && x.count > 1)
          const other = g?.files.find((f) => f.id !== info.id)
          if (other) showToast(`Duplicado: ya existe «${other.name}» con el mismo contenido`)
        } catch { /* el aviso es opcional */ }
      }
      refresh()
    } catch (err) {
      setUploads((prev) =>
        prev.map((u) => (u.key === entry.key ? { ...u, status: 'failed' as const } : u)),
      )
      handleError(err, `No se pudo subir «${entry.file.name}»`)
    }
  }

  async function uploadFolderEntries(list: { file: File; rel: string }[]) {
    const cache = new Map<string, string | null>()
    cache.set('', currentId)
    async function ensureDir(relDir: string): Promise<string | null> {
      if (cache.has(relDir)) return cache.get(relDir) ?? null
      const parts = relDir.split('/').filter(Boolean)
      let parent: string | null = cache.get('') ?? null
      let path = ''
      for (const part of parts) {
        path = path ? `${path}/${part}` : part
        if (!cache.has(path)) {
          const created = await createFolder(part, parent)
          cache.set(path, created.id)
        }
        parent = cache.get(path) ?? null
      }
      return parent
    }
    try {
      const created: UploadEntry[] = []
      for (const { file, rel } of list) {
        const dir = rel.includes('/') ? rel.slice(0, rel.lastIndexOf('/')) : ''
        const parentId = await ensureDir(dir)
        created.push({
          key: ++uploadKeyRef.current,
          name: file.name,
          file,
          parentId,
          progress: 0,
          status: 'uploading',
        })
      }
      setUploads((prev) => [...prev, ...created])
      for (const entry of created) {
        await runUpload(entry)
      }
    } catch (err) {
      handleError(err, 'No se pudo subir la carpeta')
    }
  }

  async function enqueueUploads(files: File[]) {
    const created: UploadEntry[] = files.map((file) => ({
      key: ++uploadKeyRef.current,
      name: file.name,
      file,
      parentId: currentId,
      progress: 0,
      status: 'uploading',
    }))
    setUploads((prev) => [...prev, ...created])
    // Secuencial: los archivos aparecen en la carpeta en orden y la
    // conexión no se satura; cada uno reanuda solo si hace falta.
    for (const entry of created) {
      await runUpload(entry)
    }
  }

  async function resumeEntry(entry: UploadEntry) {
    await runUpload(entry)
  }

  async function cancelEntry(entry: UploadEntry) {
    if (entry.uploadId) await cancelUpload(entry.uploadId)
    setUploads((prev) => prev.filter((u) => u.key !== entry.key))
  }

  // Al iniciar sesión: reanudar automáticamente las subidas que quedaron
  // a medias en una visita anterior (archivo guardado en IndexedDB).
  useEffect(() => {
    if (!user || resumedForUser.current === user.id) return
    resumedForUser.current = user.id
    let alive = true
    listStoredUploads()
      .then(async (stored) => {
        if (!alive || stored.length === 0) return
        const created: UploadEntry[] = stored.map(({ session, file }) => ({
          key: ++uploadKeyRef.current,
          name: file.name,
          file,
          parentId: session.parentId,
          uploadId: session.uploadId,
          progress: 0,
          status: 'uploading',
        }))
        setUploads((prev) => [...prev, ...created])
        for (const entry of created) {
          if (!alive) break
          await runUpload(entry)
        }
      })
      .catch(() => {})
    return () => {
      alive = false
    }
    // runUpload usa el estado de este render; basta al cambiar de usuario.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [user])

  function openMenu(item: FileInfo, x: number, y: number, mode: 'normal' | 'trash' = 'normal') {
    const cx = Math.max(8, Math.min(x, window.innerWidth - 216))
    const cy = Math.max(8, Math.min(y, window.innerHeight - 268))
    setMenu({ item, x: cx, y: cy, mode })
  }

  async function loadTrash() {
    setLoadingFolder(true)
    try {
      setItems(await listTrash())
    } catch (err) {
      handleError(err, 'No se pudo cargar la papelera')
    } finally {
      setLoadingFolder(false)
    }
  }

  async function loadFavorites() {
    setLoadingFolder(true)
    try {
      setItems(await listFavorites())
    } catch (err) {
      handleError(err, 'No se pudieron cargar los favoritos')
    } finally {
      setLoadingFolder(false)
    }
  }

  async function loadRecents() {
    setLoadingFolder(true)
    try {
      setItems(await listRecents(100))
    } catch (err) {
      handleError(err, 'No se pudieron cargar los recientes')
    } finally {
      setLoadingFolder(false)
    }
  }

  async function loadDuplicates() {
    setLoadingFolder(true)
    try {
      setDupGroups(await listDuplicates())
    } catch (err) {
      handleError(err, 'No se pudieron buscar duplicados')
    } finally {
      setLoadingFolder(false)
    }
  }

  async function loadSettings() {
    const [s, a, t, tb, tf, ti, h] = await Promise.allSettled([
      listSessions(),
      getActivity(100),
      getUsageByType(),
      getTeraboxStatus(),
      get2faStatus(),
      getIntegrityStatus(),
      getHealth(),
    ])
    if (s.status === 'fulfilled') setSessionsList(s.value)
    if (a.status === 'fulfilled') setActivityList(a.value)
    if (t.status === 'fulfilled') setByTypeList(t.value)
    if (tb.status === 'fulfilled') setTbStatus(tb.value)
    if (tf.status === 'fulfilled') setTwofaStatus(tf.value)
    if (ti.status === 'fulfilled') setIntegrityStatus(ti.value)
    if (h.status === 'fulfilled') setHealth(h.value)
  }

  function goSection(next: Section) {
    setSection(next)
    setMenu(null)
    setSelectedIds([])
    setQuery('')
    setSearchResults(null)
    if (next === 'trash') void loadTrash()
    else if (next === 'favorites') void loadFavorites()
    else if (next === 'recents') void loadRecents()
    else if (next === 'duplicates') void loadDuplicates()
    else if (next === 'settings') void loadSettings()
    else if (next === 'offline') void listOffline(user?.id ?? '').then(setOfflineEntries).catch(() => {})
    else void loadFolder(currentId)
  }

  function toggleSelect(id: string) {
    setSelectedIds((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]))
  }

  async function openItem(item: FileInfo) {
    setSection('files')
    if (!item.is_dir) {
      setPreviewOfflineUrl(null)
      setEditorOpen(false)
      setPreview(item)
      return
    }
    setQuery('')
    setSearchResults(null)
    if (searchResults !== null) {
      // Venimos de búsqueda: reconstruir migas desde el backend.
      try {
        const chain = await getPath(item.id)
        setStack([ROOT_CRUMB, ...chain.map((c) => ({ id: c.id, name: c.name }))])
        setCurrentId(item.id)
        await loadFolder(item.id)
        return
      } catch (err) {
        handleError(err, 'No se pudo abrir la carpeta')
        return
      }
    }
    setStack((prev) => [...prev, { id: item.id, name: item.name }])
    setCurrentId(item.id)
    await loadFolder(item.id)
  }

  async function goCrumb(index: number) {
    setSection('files')
    const target = stack[index]
    setQuery('')
    setSearchResults(null)
    setStack(stack.slice(0, index + 1))
    setCurrentId(target.id)
    await loadFolder(target.id)
  }

  function downloadItem(item: FileInfo) {
    const a = document.createElement('a')
    a.href = downloadUrl(item.id)
    a.download = item.name
    document.body.appendChild(a)
    a.click()
    a.remove()
  }

  async function saveForOffline(selected: FileInfo[]) {
    if (!user || selected.length === 0) return
    setMenu(null)
    setOfflineProgress(0)
    try {
      await requestPersistentStorage()
      const current = await listOffline(user.id)
      const byKey = new Map(current.map((entry) => [entry.key, entry]))
      const pending: { item: FileInfo; path: string }[] = []
      async function collect(item: FileInfo, path: string): Promise<void> {
        pending.push({ item, path })
        if (item.is_dir) {
          const children = await listFolder(item.id)
          for (const child of children) await collect(child, `${path}/${child.name}`)
        }
      }
      for (const item of selected) await collect(item, item.name)
      let totalNew = offlineUsage(current)
      for (const [index, { item, path }] of pending.entries()) {
        const key = offlineKey(user.id, item.id)
        const previous = byKey.get(key)
        if (item.is_dir) {
          await saveOfflineEntry({ key, owner: user.id, item, path, savedAt: new Date().toISOString() })
          continue
        }
        const response = await fetch(downloadUrl(item.id), { credentials: 'same-origin' })
        if (!response.ok) throw new Error(`No se pudo descargar ${item.name}`)
        const blob = await response.blob()
        totalNew = totalNew - (previous?.blob?.size ?? 0) + blob.size
        if (totalNew > offlineLimit) {
          throw new Error(`Se alcanzó el límite sin conexión (${formatSize(offlineLimit)})`)
        }
        await saveOfflineEntry({ key, owner: user.id, item, path, savedAt: new Date().toISOString(), blob })
        byKey.set(key, { key, owner: user.id, item, path, savedAt: new Date().toISOString(), blob })
        setOfflineProgress(Math.round((index + 1) / pending.length * 100))
      }
      setOfflineEntries(await listOffline(user.id))
      showToast(`Guardado sin conexión: ${selected.length} elemento(s)`)
    } catch (err) {
      handleError(err, 'No se pudo guardar para usar sin conexión')
    } finally {
      setOfflineProgress(null)
    }
  }

  async function removeOfflineTree(entry: OfflineEntry) {
    if (!user) return
    const prefix = entry.path.endsWith('/') ? entry.path : `${entry.path}/`
    const targets = offlineEntries.filter((candidate) => candidate.path === entry.path || candidate.path.startsWith(prefix))
    for (const target of targets) await removeOfflineEntry(user.id, target.item.id).catch(() => {})
    setOfflineEntries(await listOffline(user.id))
    showToast('Quitado del dispositivo')
  }

  function openOfflineEntry(entry: OfflineEntry) {
    if (entry.item.is_dir) return
    setPreviewOfflineUrl(entry.blob ? URL.createObjectURL(entry.blob) : null)
    if ((entry.item.mime ?? '').startsWith('text/') || /\.(txt|md|json|csv|log|xml|html|css|js|ts|rs|toml)$/i.test(entry.item.name)) {
      void entry.blob?.text().then((text) => setPreviewText(text.slice(0, 2_000_000)))
    }
    setPreview(entry.item)
  }

  function closePreview() {
    setPreview(null)
    setEditorOpen(false)
    setPreviewOfflineUrl(null)
  }

  function openShare(item: FileInfo) {
    setShareExpiry('never')
    setSharePassword('')
    setCreatedShare(null)
    setCopied(false)
    setSharesList([])
    setModal({ type: 'share', item })
    getConfig()
      .then((c) => setPublicUrl(c.public_url ?? null))
      .catch(() => {})
    listShares(item.id)
      .then(setSharesList)
      .catch((err: unknown) => handleError(err, 'No se pudieron cargar los enlaces'))
  }

  async function doCreateShare(item: FileInfo) {
    try {
      const created = await createShare(item.id, {
        expires_in_days: shareExpiry === 'never' ? null : Number(shareExpiry),
        password: sharePassword || undefined,
      })
      setCreatedShare(created)
      setSharePassword('')
      showToast('Enlace creado')
      setSharesList(await listShares(item.id))
    } catch (err) {
      handleError(err, 'No se pudo crear el enlace')
    }
  }

  async function doRevokeShare(item: FileInfo, shareId: string) {
    try {
      await revokeShare(shareId)
      if (createdShare?.id === shareId) setCreatedShare(null)
      setSharesList(await listShares(item.id))
      showToast('Enlace revocado')
    } catch (err) {
      handleError(err, 'No se pudo revocar el enlace')
    }
  }

  function openFolderShare(item: FileInfo) {
    setShareExpiry('never')
    setSharePassword('')
    setCreatedShare(null)
    setCopied(false)
    setFolderSharesList([])
    setModal({ type: 'shareFolder', item })
    getConfig()
      .then((c) => setPublicUrl(c.public_url ?? null))
      .catch(() => {})
    listFolderShares(item.id)
      .then(setFolderSharesList)
      .catch((err: unknown) => handleError(err, 'No se pudieron cargar los enlaces'))
  }

  async function doCreateFolderShare(item: FileInfo) {
    try {
      const created = await createFolderShare(item.id, {
        expires_in_days: shareExpiry === 'never' ? null : Number(shareExpiry),
        password: sharePassword || undefined,
      })
      setCreatedShare(created)
      setSharePassword('')
      showToast('Enlace de carpeta creado')
      setFolderSharesList(await listFolderShares(item.id))
    } catch (err) {
      handleError(err, 'No se pudo crear el enlace de la carpeta')
    }
  }

  async function doRevokeFolderShare(item: FileInfo, shareId: string) {
    try {
      await revokeFolderShare(item.id, shareId)
      if (createdShare?.id === shareId) setCreatedShare(null)
      setFolderSharesList(await listFolderShares(item.id))
      showToast('Enlace revocado')
    } catch (err) {
      handleError(err, 'No se pudo revocar el enlace')
    }
  }

  async function copyCreatedLink() {
    if (!createdShare) return
    const link = `${publicUrl ?? window.location.origin}${createdShare.url_path}`
    try {
      await navigator.clipboard.writeText(link)
      setCopied(true)
      setTimeout(() => setCopied(false), 2000)
    } catch {
      showToast('Copia el enlace manualmente desde el campo de texto')
    }
  }

  async function bulkDownload() {
    const source = searchResults ?? items
    const chosen = source.filter((i) => selectedIds.includes(i.id))
    for (const item of chosen) {
      const a = document.createElement('a')
      a.href = item.is_dir ? zipUrl(item.id) : downloadUrl(item.id)
      a.download = item.is_dir ? `${item.name}.zip` : item.name
      document.body.appendChild(a)
      a.click()
      a.remove()
      await new Promise((r) => setTimeout(r, 350))
    }
  }

  function menuAction(action: string, item: FileInfo) {
    setMenu(null)
    switch (action) {
      case 'open':
        void openItem(item)
        break
      case 'edit':
        setPreviewOfflineUrl(null)
        setPreview(item)
        setEditorOpen(true)
        break
      case 'download':
        downloadItem(item)
        break
      case 'offline':
        void saveForOffline([item])
        break
      case 'rename':
        setModalText(item.name)
        setModal({ type: 'rename', item })
        break
      case 'move':
        setMoveTarget(item.parent_id)
        setModal({ type: 'move', item })
        listFolders()
          .then(setAllFolders)
          .catch((err: unknown) => handleError(err, 'No se pudieron cargar las carpetas'))
        break
      case 'delete':
        setModal({ type: 'delete', item })
        break
      case 'restore':
        restoreFile(item.id)
          .then(() => {
            showToast('Restaurado')
            refresh()
          })
          .catch((err: unknown) => handleError(err, 'No se pudo restaurar'))
        break
      case 'permanent':
        setModal({ type: 'deletePermanent', item })
        break
      case 'share':
        openShare(item)
        break
      case 'shareFolder':
        openFolderShare(item)
        break
      case 'favorite':
        toggleFavorite(item.id)
          .then((r) => {
            showToast(r.favorite ? 'Añadido a favoritos' : 'Quitado de favoritos')
            refresh()
          })
          .catch((err: unknown) => handleError(err, 'No se pudo cambiar el favorito'))
        break
      case 'metadata': {
        const color = window.prompt('Etiqueta de color (red, orange, yellow, green, blue, purple):', item.color_tag ?? '')
        if (color === null) break
        const note = window.prompt('Nota del archivo:', item.note ?? '')
        if (note === null) break
        void updateMetadata(item.id, { color_tag: color || null, note: note || null })
          .then(() => { showToast('Etiqueta y nota guardadas'); refresh() })
          .catch((err: unknown) => handleError(err, 'No se pudieron guardar los metadatos'))
        break
      }
      case 'exportFolder': {
        void exportFolder(item.id)
          .then((r) => showToast(`Exportado a ${r.path} (${r.files} archivos)`))
          .catch((err: unknown) => handleError(err, 'No se pudo exportar a carpeta'))
        break
      }
      case 'zip': {
        const a = document.createElement('a')
        a.href = zipUrl(item.id)
        a.download = `${item.name}.zip`
        document.body.appendChild(a)
        a.click()
        a.remove()
        break
      }
    }
  }

  async function doCreateBulkShares(items: FileInfo[]) {
    const created: { name: string; url_path: string }[] = []
    for (const f of items.filter((i) => !i.is_dir)) {
      try {
        const s = await createShare(f.id, {})
        created.push({ name: f.name, url_path: s.url_path })
      } catch {
        /* se sigue con el resto */
      }
    }
    setBulkCreated(created)
    showToast(`Creados ${created.length} enlace(s)`)
  }

  async function submitModal() {
    if (!modal || modal.type === 'share' || modal.type === 'shareMany' || modal.type === 'shareFolder') return
    try {
      if (modal.type === 'rename') {
        const name = modalText.trim()
        if (!name) return
        await renameFile(modal.item.id, name)
        showToast('Renombrado')
      } else if (modal.type === 'newFolder') {
        const name = modalText.trim()
        if (!name) return
        await createFolder(name, currentId)
        showToast('Carpeta creada')
      } else if (modal.type === 'delete') {
        setLeavingIds([modal.item.id])
        await new Promise((r) => setTimeout(r, document.documentElement.dataset.anim === 'off' ? 0 : 240))
        await deleteFile(modal.item.id)
        setLeavingIds([])
        showToast('Movido a la papelera')
      } else if (modal.type === 'deletePermanent') {
        await permanentDelete(modal.item.id)
        showToast('Borrado para siempre')
      } else if (modal.type === 'emptyTrash') {
        await emptyTrash()
        showToast('Papelera vaciada')
      } else if (modal.type === 'bulkMove') {
        for (const id of modal.ids) {
          await moveFile(id, moveTarget)
        }
        showToast('Movidos')
        setSelectedIds([])
      } else if (modal.type === 'deleteMany') {
        setLeavingIds(modal.ids)
        await new Promise((r) => setTimeout(r, document.documentElement.dataset.anim === 'off' ? 0 : 240))
        for (const id of modal.ids) {
          await deleteFile(id)
        }
        showToast('Movidos a la papelera')
        setSelectedIds([])
      } else if (modal.type === 'move') {
        if (moveTarget === modal.item.parent_id) {
          setModal(null)
          return
        }
        await moveFile(modal.item.id, moveTarget)
        showToast('Movido')
      }
      setModal(null)
      refresh()
    } catch (err) {
      handleError(err, 'No se pudo completar la operación')
    }
  }

  async function doLogout() {
    try {
      await logout()
    } catch {
      /* da igual: la cookie manda */
    }
    setUser(null)
    if (user) await clearOffline(user.id).catch(() => {})
    localStorage.removeItem('midrive.cachedUser')
    setOfflineEntries([])
    setPreview(null)
    setMenu(null)
  }

  useEffect(() => {
    if (!setupData?.otpauth_url) {
      setQrSrc('')
      return
    }
    let alive = true
    void import('qrcode')
      .then(({ default: QRCode }) => QRCode.toDataURL(setupData.otpauth_url, { width: 220, margin: 1 }))
      .then((u) => { if (alive) setQrSrc(u) })
      .catch(() => {})
    return () => {
      alive = false
    }
  }, [setupData])

  if (shareToken) {
    return <SharePage token={shareToken} />
  }
  if (albumShareToken) {
    return <AlbumSharePage token={albumShareToken} />
  }
  if (folderShareToken) {
    return <FolderSharePage token={folderShareToken} />
  }

  if (!authChecked) {
    return (
      <section className="login-screen">
        <div className="login-card">
          <div className="login-logo"><LogoWithHat season={resolvedSeason} />MiDrive</div>
          <Skeleton lines={3} label="Cargando" />
        </div>
      </section>
    )
  }

  if (!user) {
    if (!online) {
      return (
        <section className="login-screen">
          <div className="login-card" role="alert">
            <div className="login-logo"><LogoWithHat season={resolvedSeason} />MiDrive</div>
            <h1>Tu PC no está disponible ahora</h1>
            <p className="login-sub">Puedes ver tus archivos guardados sin conexión desde la aplicación.</p>
            <button className="btn primary big" type="button" onClick={() => window.location.reload()}>
              Reintentar
            </button>
          </div>
        </section>
      )
    }
    return <LoginScreen allowRegistration={allowRegistration} onAuthed={setUser} season={resolvedSeason} />
  }

  const visible: FileInfo[] = searchResults ?? items
  const searching = section === 'files' && searchResults !== null
  const sectionTitle =
    section === 'trash'
      ? 'Papelera'
      : section === 'favorites'
        ? 'Favoritos'
        : section === 'recents'
          ? 'Recientes'
            : section === 'duplicates'
              ? 'Duplicados'
              : section === 'offline'
                ? 'Sin conexión'
              : 'Ajustes'
  const visibleProcessed = ((): FileInfo[] => {
    let list = [...visible]
    if (section === 'files' || section === 'favorites' || section === 'recents') {
      if (filterType !== 'all') {
        list = list.filter((i) => i.is_dir || categoryOfClient(i) === filterType)
      }
      list.sort((a, b) => {
        if (a.is_dir !== b.is_dir) return a.is_dir ? -1 : 1
        switch (sortMode) {
          case 'date':
            return b.updated_at.localeCompare(a.updated_at)
          case 'size':
            return b.size - a.size || a.name.localeCompare(b.name)
          case 'type':
            return (
              categoryOfClient(a).localeCompare(categoryOfClient(b)) || a.name.localeCompare(b.name)
            )
          default:
            return a.name.localeCompare(b.name)
        }
      })
    }
    return list
  })()
  const previewList = visibleProcessed.filter((i) => !i.is_dir)
  const byId = new Map(allFolders.map((f) => [f.id, f]))
  const sortedFolders = [...allFolders].sort((a, b) => {
    const d = folderDepth(a, byId) - folderDepth(b, byId)
    return d !== 0 ? d : a.name.localeCompare(b.name)
  })
  const allDone = uploads.length > 0 && uploads.every((u) => u.status !== 'uploading')
  const modalTitle = !modal
    ? ''
    : modal.type === 'rename'
      ? 'Renombrar'
      : modal.type === 'newFolder'
        ? 'Nueva carpeta'
        : modal.type === 'delete'
          ? 'Mover a la papelera'
          : modal.type === 'deletePermanent'
            ? 'Borrar definitivamente'
            : modal.type === 'emptyTrash'
              ? 'Vaciar papelera'
              : modal.type === 'move' || modal.type === 'bulkMove'
                ? 'Mover a…'
                : modal.type === 'deleteMany'
                  ? 'Mover a la papelera'
                  : modal.type === 'shareFolder'
                    ? 'Compartir carpeta'
                    : modal.type === 'shareMany'
                      ? 'Compartir enlaces'
                      : 'Compartir enlace'

  async function do2faSetup() {
    try {
      const r = await setup2fa(setupPw)
      setSetupData(r)
      setSetupPw('')
    } catch (err) {
      handleError(err, 'No se pudo iniciar la activación 2FA')
    }
  }

  async function do2faEnable() {
    try {
      await enable2fa(enableCodeVal)
      showToast('2FA activado')
      setSetupData(null)
      setEnableCodeVal('')
      void loadSettings()
    } catch (err) {
      handleError(err, 'Código incorrecto')
    }
  }

  async function do2faRegen() {
    try {
      const r = await regenRecovery(regenPw)
      setNewCodes(r.recovery_codes)
      setRegenPw('')
    } catch (err) {
      handleError(err, 'No se pudieron generar códigos nuevos')
    }
  }

  async function do2faDisable() {
    try {
      await disable2fa(disPw, disCode)
      showToast('2FA desactivado')
      setDisPw('')
      setDisCode('')
      void loadSettings()
    } catch (err) {
      handleError(err, 'No se pudo desactivar el 2FA')
    }
  }

  async function doIntegrityRun() {
    try {
      const s = await runIntegrityCheck()
      showToast(`Comprobados ${s.checked}: ${s.ok} correctos, ${s.missing} faltantes, ${s.corrupt} corruptos`)
      void loadSettings()
    } catch (err) {
      handleError(err, 'No se pudo comprobar la integridad')
    }
  }

  async function submitChangePassword(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault()
    if (pwNew !== pwRepeat) {
      showToast('Las contraseñas nuevas no coinciden')
      return
    }
    try {
      await changePassword(pwCurrent, pwNew)
      setPwCurrent('')
      setPwNew('')
      setPwRepeat('')
      showToast('Contraseña cambiada')
    } catch (err) {
      handleError(err, 'No se pudo cambiar la contraseña')
    }
  }

  const activityLabel: Record<string, string> = {
    upload: 'Subida',
    trash: 'A la papelera',
    restore: 'Restaurado',
    delete_permanent: 'Borrado definitivo',
    empty_trash: 'Papelera vaciada',
    share_create: 'Enlace creado',
    share_revoke: 'Enlace revocado',
    share_unlock_failed: 'Desbloqueo fallido',
    login_failed: 'Inicio fallido',
    password_change: 'Contraseña cambiada',
  }

  const duplicatesView = (
    <div className="settings-view">
      {dupGroups.length === 0 ? (
        <p className="empty-state">
          <EmptyArt />
          No tienes archivos duplicados. ¡Limpio!
        </p>
      ) : (
        dupGroups.map((g) => (
          <section key={g.sha256} className="settings-card dup-group">
            <h3>
              «{g.files[0]?.name}» ×{g.count}
            </h3>
            <p className="confirm-text">
              {g.count} copias de {formatSize(g.size)} · ocupan {formatSize(g.size * g.count)} (
              {formatSize(g.size * (g.count - 1))} recuperables si borras las copias)
            </p>
            <ul className="dup-files">
              {g.files.map((f) => (
                <li key={f.id}>
                  <span className="dup-name">{f.name}</span>
                  <span className="item-meta">
                    {formatSize(f.size)} · {formatDate(f.updated_at)}
                  </span>
                  <button
                    className="btn small danger-ghost"
                    type="button"
                    onClick={() => {
                      void deleteFile(f.id)
                        .then(() => {
                          showToast('Movido a la papelera')
                          void loadDuplicates()
                          loadUsage()
                        })
                        .catch((err: unknown) => handleError(err, 'No se pudo borrar'))
                    }}
                  >
                    Borrar
                  </button>
                </li>
              ))}
            </ul>
          </section>
        ))
      )}
    </div>
  )

  const tbTokenLabel = !tbStatus?.enabled
    ? 'Desactivado'
    : tbStatus.token_state === 'ok'
      ? 'En línea'
      : tbStatus.token_state === 'needs_passphrase'
        ? 'Falta la contraseña maestra'
        : tbStatus.token_state === 'not_configured'
          ? 'Sin configurar'
          : 'No responde'

  const renderVisibleItem = (idx: number) => {
    const item = visibleProcessed[idx]
    return (
      <ItemRow
        key={item.id}
        item={item}
        index={idx}
        listMode={searching || section === 'trash' || viewMode === 'list'}
        metaOverride={section === 'trash' && item.deleted_at ? `Borrado el ${formatDate(item.deleted_at)}` : undefined}
        selected={selectedIds.includes(item.id)}
        leaving={leavingIds.includes(item.id)}
        onToggleSelect={section === 'trash' ? undefined : toggleSelect}
        onOpen={(it, x, y) => {
          if (section === 'trash') openMenu(it, x, y, 'trash')
          else void openItem(it)
        }}
        onMenu={(it, x, y) => openMenu(it, x, y, section === 'trash' ? 'trash' : 'normal')}
        onMoveDrop={(source, target) => {
          void moveFile(source.id, target.id).then(() => {
            showToast(`Movido a ${target.name}`)
            refresh()
          }).catch((err: unknown) => handleError(err, 'No se pudo mover'))
        }}
      />
    )
  }

  const settingsView = section === 'settings' ? (
    <Suspense fallback={<div className="settings-view" aria-label="Cargando ajustes" />}>
       <LazySettingsView {...{ tbStatus, tbTokenLabel, formatSize, resyncTerabox, showToast, loadSettings, handleError, restoreFromTerabox, themePref, setThemePref, animPref, setAnimPref, seasonPref, setSeasonPref, SEASON_LABELS, resolvedSeason, twofaStatus, setupData, setupPw, setSetupPw, do2faSetup, qrSrc, enableCodeVal, setEnableCodeVal, do2faEnable, setSetupData, newCodes, setNewCodes, regenPw, setRegenPw, do2faRegen, disPw, setDisPw, disCode, setDisCode, do2faDisable, integrityStatus, doIntegrityRun, submitChangePassword, pwCurrent, setPwCurrent, pwNew, setPwNew, pwRepeat, setPwRepeat, sessionsList, formatDate, doLogout, revokeSession, byTypeList, activityList, activityLabel, user, health, offlineLimit, setOfflineLimit, offlineUsage: offlineUsage(offlineEntries) }} />
    </Suspense>
  ) : null
  const adminView = section === 'admin' ? <AdminView /> : null
  const offlineView = section === 'offline' ? (
    <OfflineView
      entries={offlineEntries}
      used={offlineUsage(offlineEntries)}
      limit={offlineLimit}
      progress={offlineProgress}
      formatSize={formatSize}
      onOpen={openOfflineEntry}
      onRemove={(entry) => void removeOfflineTree(entry)}
    />
  ) : null
  const galleryView = section === 'photos' ? <GalleryView /> : null
  const dailyView = section === 'daily' ? <DailyView onOpen={(item) => void openItem(item)} /> : null
  const commands = [
    { label: 'Inicio', action: () => goSection('daily') },
    { label: 'Archivos', action: () => goCrumb(0) },
    { label: 'Fotos', action: () => goSection('photos') },
    { label: 'Favoritos', action: () => goSection('favorites') },
    { label: 'Recientes', action: () => goSection('recents') },
    { label: 'Sin conexión', action: () => goSection('offline') },
    { label: 'Ajustes', action: () => goSection('settings') },
    { label: 'Administración de cuentas', action: () => goSection('admin') },
    { label: 'Subir archivos', action: () => fileInputRef.current?.click() },
    { label: 'Mostrar bienvenida', action: () => setOnboardingOpen(true) },
    { label: 'Modo compacto', action: () => setDensity((d) => (d === 'compact' ? 'comfortable' : 'compact')) },
  ]
  const filteredCommands = commands.filter((command) => command.label.toLowerCase().includes(commandQuery.toLowerCase()))

  return (
    <>
      <a className="skip-link" href="#contenido">Saltar al contenido</a>
      <div id="app">
       <div className="app-shell">
        <aside className="sidebar" aria-label="Panel lateral">
          <div className="rail-brand"><LogoWithHat season={resolvedSeason} size={38} /><span>MiDrive</span></div>
           <nav className="rail-nav">
            <button
              className={`rail-nav-btn${section === 'daily' ? ' active' : ''}`}
              type="button"
              onClick={() => goSection('daily')}
            >
              <HomeIcon /> Inicio
            </button>
            <button
              className={`rail-nav-btn${section === 'files' ? ' active' : ''}`}
              type="button"
              onClick={() => void goCrumb(0)}
            >
              <HomeIcon /> Archivos
            </button>
            <button
              className={`rail-nav-btn${section === 'photos' ? ' active' : ''}`}
              type="button"
              onClick={() => goSection('photos')}
            >
              <EyeIcon /> Fotos
            </button>
            <button
              className={`rail-nav-btn${section === 'trash' ? ' active' : ''}`}
              type="button"
              onClick={() => goSection('trash')}
            >
              <TrashIcon /> Papelera
            </button>
            <button
              className={`rail-nav-btn${section === 'favorites' ? ' active' : ''}`}
              type="button"
              onClick={() => goSection('favorites')}
            >
              <StarIcon filled={section === 'favorites'} /> Favoritos
            </button>
            <button
              className={`rail-nav-btn${section === 'recents' ? ' active' : ''}`}
              type="button"
              onClick={() => goSection('recents')}
            >
              <ClockIcon /> Recientes
            </button>
            <button
              className={`rail-nav-btn${section === 'duplicates' ? ' active' : ''}`}
              type="button"
              onClick={() => goSection('duplicates')}
            >
              <DigitsIcon /> Duplicados
            </button>
            <button
              className={`rail-nav-btn${section === 'offline' ? ' active' : ''}`}
              type="button"
              onClick={() => goSection('offline')}
            >
              <EyeIcon /> Sin conexión
            </button>
            <button
              className={`rail-nav-btn${section === 'settings' ? ' active' : ''}`}
              type="button"
              onClick={() => goSection('settings')}
            >
              <SettingsIcon /> Ajustes
            </button>
          </nav>
          {usage && <StorageCard usage={usage} />}
          <div className="rail-spacer" />
          <div className="rail-user">
            <span className="avatar" aria-hidden="true">{user.username.slice(0, 1)}</span>
            <span className="rail-user-main">
              <span className="rail-user-name">{user.username}</span>
              <span className="rail-user-sub">Sesión iniciada</span>
            </span>
            <button
              className="icon-btn"
              type="button"
              title={theme === 'dark' ? 'Tema claro' : 'Tema oscuro'}
              aria-label="Cambiar tema"
              onClick={() => setThemePref(theme === 'dark' ? 'light' : 'dark')}
            >
              {theme === 'dark' ? <SunIcon /> : <MoonIcon />}
            </button>
            <button className="icon-btn" type="button" title="Cerrar sesión" aria-label="Cerrar sesión" onClick={() => void doLogout()}>
              <LogoutIcon />
            </button>
          </div>
        </aside>
        <div className="content">
        <header className="appbar">
          <div className="brand"><LogoWithHat season={resolvedSeason} size={30} /><span>MiDrive</span></div>
          <div className="search-box">
            <SearchIcon />
            <input
              ref={searchInputRef}
              type="search"
              placeholder="Buscar…"
              aria-label="Buscar archivos"
              autoComplete="off"
              autoCapitalize="none"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            <button type="button" className="search-advanced-toggle" aria-label="Búsqueda avanzada" onClick={() => setAdvancedOpen((open) => !open)}>⚙</button>
          </div>
          {advancedOpen && (
            <form className="advanced-search-panel" onSubmit={(event) => {
              event.preventDefault()
              void advancedSearch({
                name: query, type: advancedType, content: advancedContent,
                min_size: advancedMin ? Number(advancedMin) : undefined,
                max_size: advancedMax ? Number(advancedMax) : undefined,
              }).then((results) => {
                setSearchResults(results); setAdvancedOpen(false)
              }).catch((err: unknown) => handleError(err, 'No se pudo buscar'))
            }}>
              <strong>Búsqueda avanzada</strong>
              <input value={advancedType} onChange={(e) => setAdvancedType(e.target.value)} placeholder="Tipo MIME (text/markdown)" aria-label="Tipo MIME" />
              <input value={advancedContent} onChange={(e) => setAdvancedContent(e.target.value)} placeholder="Texto dentro del archivo" aria-label="Buscar dentro del contenido" />
              <input type="number" value={advancedMin} onChange={(e) => setAdvancedMin(e.target.value)} placeholder="Tamaño mínimo" aria-label="Tamaño mínimo" />
              <input type="number" value={advancedMax} onChange={(e) => setAdvancedMax(e.target.value)} placeholder="Tamaño máximo" aria-label="Tamaño máximo" />
              <button type="submit" className="primary-button">Buscar</button>
            </form>
          )}
          <div className="appbar-actions">
            <button
              className="icon-btn"
              type="button"
              title={theme === 'dark' ? 'Tema claro' : 'Tema oscuro'}
              aria-label="Cambiar tema"
              onClick={() => setThemePref(theme === 'dark' ? 'light' : 'dark')}
            >
              {theme === 'dark' ? <SunIcon /> : <MoonIcon />}
            </button>
            <button className="icon-btn" type="button" title="Cerrar sesión" aria-label="Cerrar sesión" onClick={() => void doLogout()}>
              <LogoutIcon />
            </button>
          </div>
        </header>

        <div className="toolbar">
          <nav className="breadcrumbs" aria-label="Ruta">
            {section !== 'files' ? (
              <span className="crumb current" aria-current="page">{sectionTitle}</span>
            ) : (
              <>
            {stack.map((crumb, i) => (
              <span key={crumb.id ?? 'root'} style={{ display: 'contents' }}>
                {i > 0 && <span className="crumb-sep">›</span>}
                <button
                  className={`crumb${i === stack.length - 1 && !searching ? ' current' : ''}`}
                  type="button"
                  onClick={() => void goCrumb(i)}
                >
                  {crumb.name}
                </button>
              </span>
            ))}
              </>
            )}
          </nav>
          <div className="toolbar-actions">
            <Tabs
              value={viewMode}
              onValueChange={(v) => setViewMode(v as ViewMode)}
              aria-label="Vista de archivos"
            >
              <TabsList aria-label="Vista de archivos">
                <TabsTrigger value="grid" aria-label="Vista en cuadrícula" title="Vista en cuadrícula">
                  <GridIcon />
                </TabsTrigger>
                <TabsTrigger value="list" aria-label="Vista en lista" title="Vista en lista">
                  <ListIcon />
                </TabsTrigger>
              </TabsList>
            </Tabs>
            <button
              className="icon-btn"
              type="button"
              aria-pressed={density === 'compact'}
              aria-label="Modo compacto"
              title="Modo compacto"
              onClick={() => setDensity((d) => (d === 'compact' ? 'comfortable' : 'compact'))}
            >
              <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true"><path d="M4 6h16M4 10h16M4 14h16M4 18h16" /></svg>
            </button>
            {section === 'trash' ? (
              <ArcButton
                variant="danger"
                type="button"
                disabled={items.length === 0}
                onClick={() => setModal({ type: 'emptyTrash' })}
              >
                <TrashIcon /> Vaciar papelera
              </ArcButton>
            ) : section === 'files' ? (
              <>
            <button
              className="btn"
              type="button"
              onClick={() => {
                setModalText('')
                setModal({ type: 'newFolder' })
              }}
            >
              Nueva carpeta
            </button>
            <button className="btn primary" type="button" onClick={() => fileInputRef.current?.click()}>
              <PlusIcon /> Subir
            </button>
            <button className="btn" type="button" onClick={() => cameraInputRef.current?.click()}>
              <CameraIcon /> Foto
            </button>
            <button className="btn" type="button" onClick={() => folderInputRef.current?.click()}>
              <FolderPlusIcon /> Carpeta
            </button>
            {/* Galería/archivos: en el móvil el selector ofrece Fotos y Cámara. */}
            <input
              ref={fileInputRef}
              type="file"
              multiple
              accept="image/*,video/*,audio/*,.pdf,.txt,.md,.csv,.zip,.doc,.docx,.xls,.xlsx,.ppt,.pptx"
              hidden
              onChange={(e) => {
                const files = e.target.files ? Array.from(e.target.files) : []
                if (files.length > 0) void enqueueUploads(files)
                e.target.value = ''
              }}
            />
            {/* Cámara directa (móvil): capture=environment abre la cámara trasera. */}
            <input
              ref={cameraInputRef}
              type="file"
              accept="image/*,video/*"
              capture="environment"
              hidden
              onChange={(e) => {
                const files = e.target.files ? Array.from(e.target.files) : []
                if (files.length > 0) void enqueueUploads(files)
                e.target.value = ''
              }}
            />
            <input
              ref={(el) => {
                if (el) {
                  el.setAttribute('webkitdirectory', '')
                  folderInputRef.current = el
                }
              }}
              type="file"
              multiple
              hidden
              aria-label="Subir carpeta completa"
              onChange={(e) => {
                const files = e.target.files ? Array.from(e.target.files) : []
                if (files.length > 0) {
                  void uploadFolderEntries(
                    files.map((f) => ({ file: f, rel: f.webkitRelativePath || f.name })),
                  )
                }
                e.target.value = ''
              }}
            />
              </>
            ) : null}
          </div>
        </div>

        {(section === 'files' || section === 'favorites' || section === 'recents') && (
          <div className="filter-row">
            <label className="sort-label">
              Ordenar{' '}
              <select
                className="sort-select"
                value={sortMode}
                aria-label="Ordenar por"
                onChange={(e) => setSortMode(e.target.value as SortMode)}
              >
                <option value="name">Nombre</option>
                <option value="date">Fecha</option>
                <option value="size">Tamaño</option>
                <option value="type">Tipo</option>
              </select>
            </label>
            <div className="filter-chips" role="group" aria-label="Filtrar por tipo">
              {(
                [
                  ['all', 'Todo'],
                  ['imagen', 'Imágenes'],
                  ['video', 'Vídeos'],
                  ['audio', 'Audio'],
                  ['documento', 'Documentos'],
                  ['otros', 'Otros'],
                ] as [FilterType, string][]
              ).map(([v, label]) => (
                <button
                  key={v}
                  type="button"
                  className={`chip${filterType === v ? ' on' : ''}`}
                  aria-pressed={filterType === v}
                  onClick={() => setFilterType(v)}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
        )}

        {swUpdate && (
          <div className="update-banner">
            <span>Nueva versión de MiDrive disponible</span>
            <button className="btn small" type="button" onClick={applySwUpdate}>
              Recargar
            </button>
          </div>
        )}

        {integrityStatus && (integrityStatus.corrupt > 0 || integrityStatus.missing > 0) && (
          <button type="button" className="integrity-alert" role="alert" onClick={() => goSection('settings')}>
            ⚠ La integridad de algunos archivos ha fallado ({integrityStatus.corrupt} corruptos, {integrityStatus.missing} faltantes). Pulsa para verlos.
          </button>
        )}

        <p className="user-line">Sesión: {user.username}</p>

        {usage && (
          <div className="storage-row-mobile">
            <StorageCard usage={usage} />
          </div>
        )}

        {searching && (
          <p className="user-line">
            Resultados para «{query.trim()}» ({visible.length})
          </p>
        )}

        {section === 'daily' ? dailyView : section === 'photos' ? galleryView : section === 'duplicates' ? duplicatesView : section === 'settings' ? settingsView : section === 'admin' ? adminView : section === 'offline' ? offlineView : (
        <main key={currentId ?? 'root'} id="contenido" className={`items ${searching || section === 'trash' || viewMode === 'list' ? 'list-view' : 'grid-view'}`}>
          {loadingFolder
            ? Array.from({ length: 8 }).map((_, i) => (
                <div key={i} className="skeleton-card" aria-hidden="true">
                  <Skeleton lines={3} label="Cargando archivos" />
                </div>
              ))
            : (
                <Suspense fallback={<div className="virtual-list" aria-label="Cargando papelera" />}>
                  {section === 'trash' ? (
                    <LazyTrashView
                      count={visibleProcessed.length}
                      resetKey={`trash:${currentId ?? 'root'}`}
                      renderItem={renderVisibleItem}
                    />
                  ) : (
                    <LazyVirtualizedItems
                      count={visibleProcessed.length}
                      listMode={searching || viewMode === 'list'}
                      resetKey={`${currentId ?? 'root'}:${section}:${filterType}:${sortMode}`}
                      renderItem={renderVisibleItem}
                    />
                  )}
                </Suspense>
              )}
        </main>
        )}

        {!loadingFolder && section !== 'daily' && section !== 'photos' && section !== 'duplicates' && section !== 'settings' && section !== 'admin' && section !== 'offline' && visibleProcessed.length === 0 && (
          <p className="empty-state">
            <EmptyArt variant={section === 'trash' ? 'trash' : section === 'favorites' ? 'favorites' : searching || filterType !== 'all' ? 'search' : 'folder'} />
            {section === 'trash' ? (
              <>
                La papelera está vacía.
                <br />
                Lo que borres estará aquí 30 días antes de desaparecer.
              </>
            ) : section === 'favorites' ? (
              <>No tienes favoritos todavía. Marca un archivo con ☆ desde su menú ⋯.</>
            ) : section === 'recents' ? (
              <>Todavía no hay actividad reciente.</>
            ) : filterType !== 'all' && visible.length > 0 ? (
              <>Nada con este filtro en esta carpeta.</>
            ) : searching ? (
              <>Sin resultados para «{query.trim()}».</>
            ) : (
              <>
                Esta carpeta está vacía.
                <br />
                Arrastra archivos aquí o pulsa «Subir».
              </>
            )}
          </p>
        )}
        </div>{/* /content */}
       </div>{/* /app-shell */}

        <button
          className="fab"
          type="button"
          aria-label="Subir archivos"
          title="Subir archivos"
          onClick={() => fileInputRef.current?.click()}
        >
          <PlusIcon />
        </button>

        <nav className="bottom-nav" aria-label="Navegación principal">
          <button
            className={`bottom-nav-btn${section === 'files' && !searching ? ' active' : ''}`}
            type="button"
            onClick={() => void goCrumb(0)}
          >
            <HomeIcon />Archivos
          </button>
          <button
            className="bottom-nav-btn"
            type="button"
            onClick={() => {
              window.scrollTo({ top: 0, behavior: 'smooth' })
              searchInputRef.current?.focus()
            }}
          >
            <SearchIcon />Buscar
          </button>
          <button className="bottom-nav-btn center" type="button" aria-label="Subir archivos" onClick={() => fileInputRef.current?.click()}>
            <span className="fab-core"><PlusIcon /></span>
          </button>
          <button className="bottom-nav-btn" type="button" onClick={() => cameraInputRef.current?.click()}>
            <CameraIcon />Foto
          </button>
          <button
            className={`bottom-nav-btn${section === 'trash' ? ' active' : ''}`}
            type="button"
            onClick={() => goSection('trash')}
          >
            <TrashIcon />Papelera
          </button>
          <button className="bottom-nav-btn" type="button" onClick={() => setMoreOpen(true)}>
            <DotsIcon />Más
          </button>
        </nav>
      </div>

      <BottomSheet open={moreOpen} onOpenChange={setMoreOpen} title="Más opciones" detents={[0.45]} initialDetent={0}>
           <div>
            <button
              className="sheet-action"
              type="button"
              role="menuitem"
              onClick={() => {
                setMoreOpen(false)
                goSection('daily')
              }}
            >
              <HomeIcon /> Inicio
            </button>
            <button
              className="sheet-action"
              type="button"
              role="menuitem"
              onClick={() => {
                setMoreOpen(false)
                setModalText('')
                setModal({ type: 'newFolder' })
              }}
            >
              <FolderPlusIcon /> Nueva carpeta
            </button>
            <button
              className="sheet-action"
              type="button"
              role="menuitem"
              onClick={() => {
                setMoreOpen(false)
                fileInputRef.current?.click()
              }}
            >
              <PlusIcon /> Subir archivos
            </button>
            <button
              className="sheet-action"
              type="button"
              role="menuitem"
              onClick={() => {
                setMoreOpen(false)
                setViewMode(viewMode === 'grid' ? 'list' : 'grid')
              }}
            >
              {viewMode === 'grid' ? <ListIcon /> : <GridIcon />}
              Vista de {viewMode === 'grid' ? 'lista' : 'cuadrícula'}
            </button>
            <button
              className="sheet-action"
              type="button"
              role="menuitem"
              onClick={() => {
                setMoreOpen(false)
                goSection('favorites')
              }}
            >
              <StarIcon /> Favoritos
            </button>
            <button
              className="sheet-action"
              type="button"
              role="menuitem"
              onClick={() => {
                setMoreOpen(false)
                goSection('recents')
              }}
            >
              <ClockIcon /> Recientes
            </button>
            <button
              className="sheet-action"
              type="button"
              role="menuitem"
              onClick={() => {
                setMoreOpen(false)
                goSection('duplicates')
              }}
            >
              <DigitsIcon /> Duplicados
            </button>
            <button
              className="sheet-action"
              type="button"
              role="menuitem"
              onClick={() => {
                setMoreOpen(false)
                goSection('offline')
              }}
            >
              <EyeIcon /> Sin conexión
            </button>
            <button
              className="sheet-action"
              type="button"
              role="menuitem"
              onClick={() => {
                setMoreOpen(false)
                goSection('settings')
              }}
            >
              <SettingsIcon /> Ajustes
            </button>
            <button
              className="sheet-action"
              type="button"
              role="menuitem"
              onClick={() => {
                setMoreOpen(false)
                setThemePref(theme === 'dark' ? 'light' : 'dark')
              }}
            >
              {theme === 'dark' ? <SunIcon /> : <MoonIcon />}
              Tema {theme === 'dark' ? 'claro' : 'oscuro'}
            </button>
            <button
              type="button"
              role="menuitem"
              className="sheet-action danger-item"
              onClick={() => {
                setMoreOpen(false)
                void doLogout()
              }}
            >
              <LogoutIcon /> Cerrar sesión ({user.username})
            </button>
          </div>
      </BottomSheet>

      {selectedIds.length > 0 && section !== 'trash' && (
        <div className="selection-bar" role="toolbar" aria-label="Acciones con la selección">
          <span className="selection-count">{selectedIds.length} seleccionado(s)</span>
          <button className="btn small" type="button" onClick={() => void bulkDownload()}>
            Descargar
          </button>
          <button
            className="btn small"
            type="button"
            onClick={() => void saveForOffline((searchResults ?? items).filter((item) => selectedIds.includes(item.id)))}
          >
            Guardar sin conexión
          </button>
          <button
            className="btn small"
            type="button"
            onClick={() => {
              setMoveTarget(null)
              setModal({ type: 'bulkMove', ids: [...selectedIds] })
              listFolders()
                .then(setAllFolders)
                .catch((err: unknown) => handleError(err, 'No se pudieron cargar las carpetas'))
            }}
          >
            Mover
          </button>
          <button
            className="btn small"
            type="button"
            onClick={() => {
              setBulkCreated([])
              setPublicUrl(null)
              getConfig()
                .then((c) => setPublicUrl(c.public_url ?? null))
                .catch(() => {})
              setModal({
                type: 'shareMany',
                items: visibleProcessed.filter((i) => selectedIds.includes(i.id)),
              })
            }}
          >
            Compartir
          </button>
          <button
            className="btn small danger-ghost"
            type="button"
            onClick={() => setModal({ type: 'deleteMany', ids: [...selectedIds] })}
          >
            Borrar
          </button>
          <button
            className="icon-btn"
            type="button"
            aria-label="Limpiar selección"
            onClick={() => setSelectedIds([])}
          >
            ✕
          </button>
        </div>
      )}

      {menu && menu.mode === 'trash' && (
        <div className="context-menu" role="menu" style={{ left: menu.x, top: menu.y }}>
          <button type="button" role="menuitem" onClick={() => menuAction('restore', menu.item)}>
            <RestoreIcon /> Restaurar
          </button>
          <button
            type="button"
            role="menuitem"
            className="danger-item"
            onClick={() => menuAction('permanent', menu.item)}
          >
            <TrashIcon /> Borrar definitivamente
          </button>
        </div>
      )}

      {menu && menu.mode === 'normal' && (
        <div className="context-menu" role="menu" style={{ left: menu.x, top: menu.y }}>
          <button type="button" role="menuitem" onClick={() => menuAction('open', menu.item)}>
            {menu.item.is_dir ? 'Abrir' : 'Vista previa'}
          </button>
           {!menu.item.is_dir && (
            <>
              {isEditableText(menu.item) && (
                <button type="button" role="menuitem" onClick={() => menuAction('edit', menu.item)}>
                  Editar texto / Markdown
                </button>
              )}
              <button type="button" role="menuitem" onClick={() => menuAction('download', menu.item)}>
                Descargar
              </button>
              <button type="button" role="menuitem" onClick={() => menuAction('share', menu.item)}>
                <ShareIcon /> Compartir…
              </button>
            </>
          )}
          <button type="button" role="menuitem" onClick={() => menuAction('offline', menu.item)}>
            Guardar para usar sin conexión
          </button>
          {menu.item.is_dir && (
            <>
              <button type="button" role="menuitem" onClick={() => menuAction('zip', menu.item)}>
                Descargar ZIP
              </button>
              <button type="button" role="menuitem" onClick={() => menuAction('exportFolder', menu.item)}>
                Exportar a carpeta
              </button>
              <button type="button" role="menuitem" onClick={() => menuAction('shareFolder', menu.item)}>
                Compartir carpeta…
              </button>
            </>
          )}
          <button type="button" role="menuitem" onClick={() => menuAction('favorite', menu.item)}>
            <StarIcon filled={section === 'favorites' || !!menu.item.favorite} />
            {section === 'favorites' || menu.item.favorite ? 'Quitar de favoritos' : 'Añadir a favoritos'}
          </button>
          <button type="button" role="menuitem" onClick={() => menuAction('rename', menu.item)}>
            Renombrar
          </button>
          <button type="button" role="menuitem" onClick={() => menuAction('move', menu.item)}>
            Mover a…
          </button>
          <button type="button" role="menuitem" onClick={() => menuAction('metadata', menu.item)}>
            Etiqueta de color y nota…
          </button>
          <button
            type="button"
            role="menuitem"
            className="danger-item"
            onClick={() => menuAction('delete', menu.item)}
          >
            Borrar
          </button>
        </div>
      )}

      <Dialog open={modal !== null} onOpenChange={(o) => { if (!o) setModal(null) }}>
        {modal && (
          <DialogContent title={modalTitle}>
            <form
              className="modal-form"
              onSubmit={(e) => {
                e.preventDefault()
                void submitModal()
              }}
            >

            {(modal.type === 'rename' || modal.type === 'newFolder') && (
              <input
                type="text"
                value={modalText}
                autoFocus
                aria-label={modal.type === 'rename' ? 'Nuevo nombre' : 'Nombre de la carpeta'}
                placeholder={modal.type === 'rename' ? 'Nuevo nombre' : 'Nombre de la carpeta'}
                onChange={(e) => setModalText(e.target.value)}
              />
            )}

            {modal.type === 'delete' && (
              <p className="confirm-text">
                ¿Mover «{modal.item.name}» a la papelera?
                {modal.item.is_dir && ' Se moverá también todo su contenido.'} Podrás restaurarlo
                desde la papelera.
              </p>
            )}

            {modal.type === 'deletePermanent' && (
              <p className="confirm-text">
                ¿Borrar para siempre «{modal.item.name}»?
                {modal.item.is_dir && ' Se eliminará también todo su contenido.'} Esta acción{' '}
                <strong>no se puede deshacer</strong>.
              </p>
            )}

            {modal.type === 'emptyTrash' && (
              <p className="confirm-text">
                Se borrarán definitivamente todos los archivos de la papelera. Esta acción{' '}
                <strong>no se puede deshacer</strong>.
              </p>
            )}

            {modal.type === 'deleteMany' && (
              <p className="confirm-text">
                ¿Mover <strong>{modal.ids.length} elementos</strong> a la papelera? Podrás
                restaurarlos desde allí.
              </p>
            )}

            {modal.type === 'bulkMove' && (
              <div className="folder-picker">
                <button
                  type="button"
                  className="folder-option"
                  disabled={moveTarget === null}
                  onClick={() => setMoveTarget(null)}
                  style={moveTarget === null ? { background: 'var(--surface-2)' } : undefined}
                >
                  Mi Drive (raíz)
                </button>
                {sortedFolders.map((f) => {
                  let disabled = modal.ids.includes(f.id)
                  if (!disabled) {
                    let cur: FileInfo | undefined = f
                    const seen = new Set<string>()
                    while (cur?.parent_id && !seen.has(cur.id)) {
                      seen.add(cur.id)
                      if (modal.ids.includes(cur.parent_id)) {
                        disabled = true
                        break
                      }
                      cur = byId.get(cur.parent_id)
                    }
                  }
                  return (
                    <button
                      key={f.id}
                      type="button"
                      className="folder-option"
                      disabled={disabled}
                      style={{
                        paddingLeft: `${folderDepth(f, byId) * 18 + 12}px`,
                        ...(moveTarget === f.id ? { background: 'var(--surface-2)' } : {}),
                      }}
                      onClick={() => setMoveTarget(f.id)}
                    >
                      {f.name}
                    </button>
                  )
                })}
              </div>
            )}

            {modal.type === 'shareMany' && (
              <div>
                <p className="confirm-text">
                  Se creará un enlace sin contraseña ni caducidad por cada archivo seleccionado
                  (las carpetas se omiten).
                </p>
                {bulkCreated.length === 0 ? (
                  <div style={{ marginTop: 12 }}>
                    <ArcButton variant="primary" type="button" onClick={() => void doCreateBulkShares(modal.items)}>
                      Crear enlaces
                    </ArcButton>
                  </div>
                ) : (
                  <div className="share-list">
                    {bulkCreated.map((c) => (
                      <div key={c.url_path} className="share-row">
                        <div className="share-row-main">
                          <div>{c.name}</div>
                          <div className="share-row-meta">{`${publicUrl ?? window.location.origin}${c.url_path}`}</div>
                        </div>
                        <ArcButton
                          variant="secondary"
                          size="sm"
                          type="button"
                          onClick={() => {
                            const link = `${publicUrl ?? window.location.origin}${c.url_path}`
                            navigator.clipboard?.writeText(link).then(
                              () => showToast('Enlace copiado'),
                              () => showToast('Copia el enlace manualmente'),
                            )
                          }}
                        >
                          Copiar
                        </ArcButton>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}

            {(modal.type === 'share' || modal.type === 'shareFolder') && (
              <div>
                {createdShare ? (
                  <>
                    <p className="confirm-text">
                      Enlace creado. Cópialo ahora: el token no se vuelve a mostrar.
                    </p>
                    <div className="share-link-row">
                      <input
                        type="text"
                        readOnly
                        value={`${publicUrl ?? window.location.origin}${createdShare.url_path}`}
                        aria-label="Enlace para compartir"
                        onFocus={(e) => e.currentTarget.select()}
                      />
                      <ArcButton variant="primary" size="sm" type="button" onClick={() => void copyCreatedLink()}>
                        {copied ? '¡Copiado!' : 'Copiar'}
                      </ArcButton>
                    </div>
                  </>
                ) : (
                  <>
                    <Select
                      label="Caducidad"
                      value={shareExpiry}
                      onValueChange={setShareExpiry}
                      options={[
                        { value: 'never', label: 'Sin caducidad' },
                        { value: '7', label: '7 días' },
                        { value: '30', label: '30 días' },
                        { value: '90', label: '90 días' },
                      ]}
                    />
                    <label className="modal-field">
                      Contraseña (opcional, mínimo 8 caracteres)
                      <input
                        type="password"
                        value={sharePassword}
                        placeholder="Sin contraseña"
                        autoComplete="off"
                        onChange={(e) => setSharePassword(e.target.value)}
                      />
                    </label>
                    <ArcButton variant="primary" type="button" onClick={() => void (modal.type === 'shareFolder' ? doCreateFolderShare(modal.item) : doCreateShare(modal.item))}>
                      Crear enlace
                    </ArcButton>
                  </>
                )}

                {(modal.type === 'shareFolder' ? folderSharesList : sharesList).length > 0 && (
                  <div className="share-list">
                    <p className="confirm-text" style={{ fontWeight: 700, color: 'var(--text)' }}>
                      Enlaces existentes
                    </p>
                    {(modal.type === 'shareFolder' ? folderSharesList : sharesList).map((s) => (
                      <div key={s.id} className="share-row">
                        <div className="share-row-main">
                          <div>{s.has_password ? 'Con contraseña' : 'Abierto'}</div>
                          <div className="share-row-meta">
                            Creado el {formatDate(s.created_at)}
                            {s.expires_at ? ` · caduca el ${formatDate(s.expires_at)}` : ' · sin caducidad'}
                            {s.last_used_at ? ` · último uso ${formatDate(s.last_used_at)}` : ''}
                          </div>
                        </div>
                        <ArcButton
                          variant="danger"
                          size="sm"
                          type="button"
                          onClick={() => void (modal.type === 'shareFolder' ? doRevokeFolderShare(modal.item, s.id) : doRevokeShare(modal.item, s.id))}
                        >
                          Revocar
                        </ArcButton>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}

            {modal.type === 'move' && (
              <div className="folder-picker">
                <button
                  type="button"
                  className="folder-option"
                  disabled={moveTarget === null && modal.item.parent_id === null}
                  onClick={() => setMoveTarget(null)}
                  style={moveTarget === null ? { background: 'var(--surface-2)' } : undefined}
                >
                  Mi Drive (raíz)
                </button>
                {sortedFolders.map((f) => {
                  // No mover dentro de sí misma ni de una descendiente.
                  let disabled = f.id === modal.item.id || f.id === modal.item.parent_id
                  if (modal.item.is_dir && !disabled) {
                    let cur: FileInfo | undefined = f
                    const seen = new Set<string>()
                    while (cur?.parent_id && !seen.has(cur.id)) {
                      seen.add(cur.id)
                      if (cur.parent_id === modal.item.id) {
                        disabled = true
                        break
                      }
                      cur = byId.get(cur.parent_id)
                    }
                  }
                  return (
                    <button
                      key={f.id}
                      type="button"
                      className="folder-option"
                      disabled={disabled}
                      style={{
                        paddingLeft: `${folderDepth(f, byId) * 18 + 12}px`,
                        ...(moveTarget === f.id ? { background: 'var(--surface-2)' } : {}),
                      }}
                      onClick={() => setMoveTarget(f.id)}
                    >
                      {f.name}
                    </button>
                  )
                })}
              </div>
            )}

            <div className="modal-actions">
              <ArcButton variant="secondary" type="button" onClick={() => setModal(null)}>
                Cancelar
              </ArcButton>
              {modal.type !== 'share' && modal.type !== 'shareMany' && (
                <ArcButton
                  variant={modal.type === 'delete' || modal.type === 'deletePermanent' || modal.type === 'emptyTrash' ? 'danger' : 'primary'}
                  type="submit"
                  disabled={
                    (modal.type === 'rename' || modal.type === 'newFolder') && modalText.trim() === ''
                  }
                >
                  {modal.type === 'delete'
                    ? 'A la papelera'
                    : modal.type === 'deletePermanent'
                      ? 'Borrar para siempre'
                      : modal.type === 'emptyTrash'
                        ? 'Vaciar'
                        : 'Aceptar'}
                </ArcButton>
              )}
            </div>
            </form>
          </DialogContent>
        )}
      </Dialog>

      {onboardingOpen && user && (
        <div className="command-backdrop" role="presentation" onMouseDown={(event) => { if (event.target === event.currentTarget) { localStorage.setItem(`midrive.onboarding.v1.${user.id}`, '1'); setOnboardingOpen(false) } }}>
          <section className="onboarding-card" role="dialog" aria-modal="true" aria-labelledby="onboarding-title">
            <p className="daily-kicker">Bienvenida</p>
            <h2 id="onboarding-title">Bienvenido a MiDrive</h2>
            <p>Tu espacio personal para guardar, buscar y compartir archivos. Empieza subiendo tu primer archivo o explora las secciones del panel.</p>
            <ul>
              <li>Ctrl+K abre la paleta de comandos.</li>
              <li>Pulsa ? para ver los atajos de teclado.</li>
              <li>Activa el modo compacto para ver más archivos a la vez.</li>
            </ul>
            <div className="onboarding-actions">
              <button type="button" className="btn" onClick={() => fileInputRef.current?.click()}>Subir archivos</button>
              <button type="button" className="btn primary" autoFocus onClick={() => { localStorage.setItem(`midrive.onboarding.v1.${user.id}`, '1'); setOnboardingOpen(false) }}>Empezar</button>
            </div>
          </section>
        </div>
      )}

      {commandOpen && (
        <div className="command-backdrop" role="presentation" onMouseDown={(event) => { if (event.target === event.currentTarget) setCommandOpen(false) }}>
          <section className="command-palette" role="dialog" aria-modal="true" aria-label="Paleta de comandos">
            <input autoFocus value={commandQuery} onChange={(event) => setCommandQuery(event.target.value)} placeholder="Buscar una acción…" aria-label="Buscar comando" />
            <div role="listbox">
              {filteredCommands.map((command) => (
                <button key={command.label} type="button" role="option" onClick={() => { setCommandOpen(false); command.action() }}>
                  <span>{command.label}</span><kbd>↵</kbd>
                </button>
              ))}
              {filteredCommands.length === 0 && <p className="daily-empty">No hay comandos para esa búsqueda.</p>}
            </div>
            <small>Ctrl+K para abrir · Esc para cerrar</small>
          </section>
        </div>
      )}

      {shortcutHelpOpen && (
        <div className="command-backdrop" role="presentation" onMouseDown={(event) => { if (event.target === event.currentTarget) setShortcutHelpOpen(false) }}>
          <section className="shortcut-help" role="dialog" aria-modal="true" aria-label="Ayuda de atajos">
            <header><h2>Atajos de teclado</h2><button type="button" aria-label="Cerrar ayuda" onClick={() => setShortcutHelpOpen(false)}>×</button></header>
            <dl>
              <div><dt><kbd>Ctrl</kbd> + <kbd>K</kbd></dt><dd>Paleta de comandos</dd></div>
              <div><dt><kbd>?</kbd></dt><dd>Mostrar esta ayuda</dd></div>
              <div><dt><kbd>Ctrl</kbd> + <kbd>A</kbd></dt><dd>Seleccionar todo</dd></div>
              <div><dt><kbd>F2</kbd></dt><dd>Renombrar selección</dd></div>
              <div><dt><kbd>Supr</kbd></dt><dd>Mover selección a la papelera</dd></div>
              <div><dt><kbd>Esc</kbd></dt><dd>Cerrar el panel abierto</dd></div>
            </dl>
          </section>
        </div>
      )}

      {preview && (
        <div
          className="preview-backdrop"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) closePreview()
          }}
        >
          <div className="preview-box" role="dialog" aria-modal="true" aria-label={preview.name}>
            <div className="preview-head">
              <span className="preview-title" title={preview.name}>{preview.name}</span>
              {isEditableText(preview) && (
                <button className="btn small" type="button" onClick={() => setEditorOpen(true)}>
                  Editar
                </button>
              )}
              <button className="icon-btn" type="button" aria-label="Cerrar" onClick={closePreview}>
                ✕
              </button>
            </div>
            {previewList.length > 1 && (
              <>
                <button
                  type="button"
                  className="icon-btn preview-nav-btn prev"
                  aria-label="Archivo anterior"
                  onClick={() => goPreview(-1)}
                >
                  <ChevronLeftIcon />
                </button>
                <button
                  type="button"
                  className="icon-btn preview-nav-btn next"
                  aria-label="Archivo siguiente"
                  onClick={() => goPreview(1)}
                >
                  <ChevronRightIcon />
                </button>
              </>
            )}
            <div
              className="preview-body"
              onTouchStart={(e) => {
                const t = e.touches[0]
                touchRef.current = {
                  x: t.clientX,
                  y: t.clientY,
                  t: Date.now(),
                  dist:
                    e.touches.length === 2
                      ? Math.hypot(e.touches[0].clientX - e.touches[1].clientX, e.touches[0].clientY - e.touches[1].clientY)
                      : 0,
                  zoom0: zoom,
                  lastTap: touchRef.current?.lastTap ?? 0,
                }
              }}
              onTouchMove={(e) => {
                const tr = touchRef.current
                if (!tr) return
                if (e.touches.length === 2 && tr.dist > 0) {
                  const d = Math.hypot(
                    e.touches[0].clientX - e.touches[1].clientX,
                    e.touches[0].clientY - e.touches[1].clientY,
                  )
                  setZoom(Math.min(4, Math.max(1, tr.zoom0 * (d / tr.dist))))
                } else if (e.touches.length === 1 && zoom > 1) {
                  const t = e.touches[0]
                  setPan((p) => ({ x: p.x + (t.clientX - tr.x), y: p.y + (t.clientY - tr.y) }))
                  tr.x = t.clientX
                  tr.y = t.clientY
                }
              }}
              onTouchEnd={(e) => {
                const tr = touchRef.current
                touchRef.current = null
                if (!tr) return
                const t = e.changedTouches[0]
                const dx = t.clientX - tr.x
                const quick = Date.now() - tr.t < 300
                if (quick && Math.abs(dx) < 12 && previewKind(preview) === 'image') {
                  // Doble toque: alterna zoom.
                  if (Date.now() - tr.lastTap < 350) {
                    if (zoom > 1) {
                      setZoom(1)
                      setPan({ x: 0, y: 0 })
                    } else {
                      setZoom(2.5)
                    }
                  } else {
                    touchRef.current = { ...tr, lastTap: Date.now() }
                  }
                  return
                }
                if (zoom === 1 && Math.abs(dx) > 55) {
                  goPreview(dx < 0 ? 1 : -1)
                }
              }}
            >
              {editorOpen && isEditableText(preview) ? (
                <TextEditor
                  item={preview}
                  onClose={() => setEditorOpen(false)}
                  onSaved={(updated) => {
                    setPreview(updated)
                    refresh()
                  }}
                />
              ) : (
                <Suspense fallback={<div className="preview-loading" aria-label="Cargando vista previa" />}>
                  <PreviewBody
                    item={preview}
                    text={previewText}
                    onDownload={() => downloadItem(preview)}
                    src={previewOfflineUrl}
                    zoom={zoom}
                    pan={pan}
                  />
                </Suspense>
              )}
            </div>
          </div>
        </div>
      )}

      {uploads.length > 0 && (
        <section className="upload-panel" aria-live="polite">
          <div className="upload-panel-head" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <span>Subidas</span>
            {allDone && (
              <button className="icon-btn" type="button" aria-label="Cerrar panel" onClick={() => setUploads([])}>
                ✕
              </button>
            )}
          </div>
          <ul className="upload-list">
            {uploads.map((u) => (
              <li key={u.key} className={u.status === 'done' ? 'upload-entry done' : u.status === 'failed' ? 'upload-entry failed' : 'upload-entry'}>
                <div className="upload-entry-name" title={u.name}>{u.name}</div>
                <div className="upload-bar">
                  <div className="upload-bar-fill" style={{ width: `${u.progress}%` }} />
                </div>
                <div className="upload-status">
                  {u.status === 'uploading' && `Subiendo… ${u.progress}%`}
                  {u.status === 'done' && '✓ Completado'}
                  {u.status === 'failed' && 'Interrumpido: se reanudará desde donde iba'}
                </div>
                {u.status === 'failed' && (
                  <div className="upload-entry-actions">
                    <button className="btn small primary" type="button" onClick={() => void resumeEntry(u)}>
                      Reanudar
                    </button>
                    <button className="btn small" type="button" onClick={() => void cancelEntry(u)}>
                      Cancelar
                    </button>
                  </div>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}

      {dragOver && (
        <div className="drop-overlay">
          <div className="drop-box">Suelta los archivos para subirlos</div>
        </div>
      )}

      {!online && (
        <div className="offline-screen" role="alert">
          <div className="offline-card">
            <div className="logo">Sin conexión</div>
            <p className="login-sub">
              No se puede contactar con tu MiDrive. Cuando vuelva Internet,
              las subidas a medias se reanudarán solas.
            </p>
            <button className="btn primary big" type="button" onClick={() => window.location.reload()}>
              Reintentar
            </button>
          </div>
        </div>
      )}

      <ArcToast
        title={toast}
        open={!!toast}
        duration={3500}
        onOpenChange={(o) => {
          if (!o) setToast('')
        }}
      />
    </>
  )
}

function StorageCard({ usage }: { usage: UsageInfo }) {
  const used = usage.used_bytes
  const trash = usage.trash_bytes ?? 0
  // Con cuota la barra es sobre la cuota; sin cuota, sobre el disco.
  // (Se evaluó el UsageMeter de Arc: fuerza textos en inglés —"MB free/used"—
  // y redondea a MB; la barra propia respeta el formato es-419 y la precisión.)
  const total = usage.quota_bytes ?? usage.disk_total_bytes
  const pct = total > 0 ? (used / total) * 100 : 0
  const width = used > 0 ? Math.max(3, Math.min(100, pct)) : 0
  const cls = pct >= 90 ? 'danger' : pct >= 75 ? 'warn' : ''
  return (
    <div className="storage-card">
      <span className="storage-title">Almacenamiento</span>
      {usage.low_disk && (
        <span className="storage-low-disk" role="alert">
          ⚠ Espacio en disco bajo
        </span>
      )}
      <div className="storage-bar" role="progressbar" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100} aria-label="Espacio usado">
        <div className={`storage-fill ${cls}`} style={{ width: `${width}%` }} />
      </div>
      <span className="storage-numbers">
        {usage.quota_bytes ? (
          <>
            <strong>{formatSize(used)}</strong> de {formatSize(usage.quota_bytes)} ({Math.round(pct)}%)
            {trash > 0 && (
              <>
                <br />
                {formatSize(trash)} en la papelera
              </>
            )}
            <br />
            SSD: {formatSize(usage.disk_free_bytes)} libres de {formatSize(usage.disk_total_bytes)}
          </>
        ) : (
          <>
            <strong>{formatSize(used)}</strong> usados · {formatSize(usage.disk_free_bytes)} libres de{' '}
            {formatSize(usage.disk_total_bytes)}
          </>
        )}
      </span>
    </div>
  )
}
