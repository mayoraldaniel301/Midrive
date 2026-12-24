// Iconos SVG inline (sin dependencias). Reciben el color por CSS (currentColor).

import type { FileInfo } from './api'

function Svg({ children, size }: { children: React.ReactNode; size?: number }) {
  return (
    <svg
      viewBox="0 0 24 24"
      width={size ?? '100%'}
      height={size ?? '100%'}
      fill="none"
      stroke="currentColor"
      strokeWidth="1.7"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {children}
    </svg>
  )
}

export function FolderIcon() {
  return (
    <Svg>
      <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" fill="currentColor" stroke="none" opacity="0.9" />
    </Svg>
  )
}

export function FileIconArt() {
  return (
    <Svg>
      <path d="M6 2h8l4 4v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2Z" />
      <path d="M14 2v4h4" />
    </Svg>
  )
}

export function ImageIcon() {
  return (
    <Svg>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <circle cx="8.5" cy="9" r="1.8" />
      <path d="m4 18 5-5 3 3 4-4 4 4" />
    </Svg>
  )
}

export function VideoIcon() {
  return (
    <Svg>
      <rect x="3" y="5" width="18" height="14" rx="2" />
      <path d="M10 9.5v5l4.5-2.5Z" fill="currentColor" stroke="none" />
    </Svg>
  )
}

export function AudioIcon() {
  return (
    <Svg>
      <path d="M9 18V5l10-2v13" />
      <circle cx="6.5" cy="18" r="2.5" />
      <circle cx="16.5" cy="16" r="2.5" />
    </Svg>
  )
}

export function PdfIcon() {
  return (
    <Svg>
      <path d="M6 2h8l4 4v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2Z" />
      <path d="M14 2v4h4" />
      <path d="M8 17c3-1 5-3 6-6" />
    </Svg>
  )
}

export function ZipIcon() {
  return (
    <Svg>
      <rect x="6" y="3" width="12" height="18" rx="2" />
      <path d="M12 3v4M12 11v3M12 18v3" strokeWidth="2.2" />
    </Svg>
  )
}

export function TextIcon() {
  return (
    <Svg>
      <path d="M6 2h8l4 4v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2Z" />
      <path d="M14 2v4h4" />
      <path d="M8 11h8M8 15h8M8 19h5" />
    </Svg>
  )
}

export function CodeIcon() {
  return (
    <Svg>
      <path d="m8 8-5 4 5 4M16 8l5 4-5 4M13.5 5l-3 14" />
    </Svg>
  )
}

export function SheetIcon() {
  return (
    <Svg>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <path d="M3 10h18M3 15h18M9 10v10M15 10v10" />
    </Svg>
  )
}

export function SunIcon() {
  return (
    <Svg size={22}>
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2v2m0 16v2M4.9 4.9l1.4 1.4m11.4 11.4 1.4 1.4M2 12h2m16 0h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />
    </Svg>
  )
}

export function MoonIcon() {
  return (
    <Svg size={22}>
      <path d="M20 13a8 8 0 1 1-7-9 6.5 6.5 0 0 0 7 9Z" />
    </Svg>
  )
}

export function LogoutIcon() {
  return (
    <Svg size={22}>
      <path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4" />
      <path d="m16 17 5-5-5-5M21 12H9" />
    </Svg>
  )
}

export function GridIcon() {
  return (
    <Svg size={20}>
      <rect x="3" y="3" width="7" height="7" rx="1.5" />
      <rect x="14" y="3" width="7" height="7" rx="1.5" />
      <rect x="3" y="14" width="7" height="7" rx="1.5" />
      <rect x="14" y="14" width="7" height="7" rx="1.5" />
    </Svg>
  )
}

export function ListIcon() {
  return (
    <Svg size={20}>
      <path d="M8 6h13M8 12h13M8 18h13" />
      <circle cx="4" cy="6" r="1" fill="currentColor" />
      <circle cx="4" cy="12" r="1" fill="currentColor" />
      <circle cx="4" cy="18" r="1" fill="currentColor" />
    </Svg>
  )
}

export function DotsIcon() {
  return (
    <Svg size={22}>
      <circle cx="12" cy="5" r="1.6" fill="currentColor" stroke="none" />
      <circle cx="12" cy="12" r="1.6" fill="currentColor" stroke="none" />
      <circle cx="12" cy="19" r="1.6" fill="currentColor" stroke="none" />
    </Svg>
  )
}

export function LogoMark({ size = 40 }: { size?: number }) {
  return (
    <svg viewBox="0 0 48 48" width={size} height={size} aria-hidden="true">
      <defs>
        <linearGradient id="midrive-logo-grad" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stopColor="#3b82f6" />
          <stop offset="100%" stopColor="#1d4ed8" />
        </linearGradient>
      </defs>
      <rect x="2" y="2" width="44" height="44" rx="12" fill="url(#midrive-logo-grad)" />
      <path d="M13 34V15l11 12 11-12v19" fill="none" stroke="#fff" strokeWidth="4.5" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  )
}

export function UserIcon() {
  return (
    <Svg size={19}>
      <circle cx="12" cy="8" r="3.6" />
      <path d="M5 20c1.2-3.2 3.8-4.8 7-4.8s5.8 1.6 7 4.8" />
    </Svg>
  )
}

export function LockIcon() {
  return (
    <Svg size={19}>
      <rect x="5" y="11" width="14" height="9" rx="2" />
      <path d="M8 11V8a4 4 0 0 1 8 0v3" />
    </Svg>
  )
}

export function EyeIcon() {
  return (
    <Svg size={20}>
      <path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12Z" />
      <circle cx="12" cy="12" r="3" />
    </Svg>
  )
}

export function EyeOffIcon() {
  return (
    <Svg size={20}>
      <path d="M4 4l16 16" />
      <path d="M9.9 6.2A9.5 9.5 0 0 1 12 6c6 0 9.5 6 9.5 6a17.4 17.4 0 0 1-2.7 3.4M6.1 8.4A16.6 16.6 0 0 0 2.5 12S6 18 12 18c1.2 0 2.3-.2 3.3-.6" />
      <path d="M9.9 9.9a3 3 0 0 0 4.2 4.2" />
    </Svg>
  )
}

export function StarIcon({ filled = false }: { filled?: boolean }) {
  return (
    <svg viewBox="0 0 24 24" width="100%" height="100%" fill={filled ? 'currentColor' : 'none'} stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="m12 3.5 2.6 5.3 5.8.8-4.2 4.1 1 5.8L12 16.7l-5.2 2.8 1-5.8L3.6 9.6l5.8-.8Z" />
    </svg>
  )
}

export function ClockIcon() {
  return (
    <Svg size={21}>
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 7.5V12l3 2" />
    </Svg>
  )
}

export function DigitsIcon() {
  return (
    <Svg size={21}>
      <rect x="8" y="8" width="12" height="13" rx="2" />
      <path d="M16 8V5a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h2" />
    </Svg>
  )
}

export function SettingsIcon() {
  return (
    <Svg size={21}>
      <path d="M4 7h9M17 7h3M4 12h3M11 12h9M4 17h11M19 17h1" />
      <circle cx="15" cy="7" r="2" />
      <circle cx="9" cy="12" r="2" />
      <circle cx="17" cy="17" r="2" />
    </Svg>
  )
}

export function PlayIcon() {
  return (
    <Svg size={20}>
      <path d="M7 4.5v15l13-7.5Z" fill="currentColor" stroke="none" />
    </Svg>
  )
}

export function PauseIcon() {
  return (
    <Svg size={20}>
      <rect x="6" y="4" width="4" height="16" rx="1" fill="currentColor" stroke="none" />
      <rect x="14" y="4" width="4" height="16" rx="1" fill="currentColor" stroke="none" />
    </Svg>
  )
}

export function VolumeIcon() {
  return (
    <Svg size={20}>
      <path d="M4 9v6h4l5 4V5L8 9H4Z" />
      <path d="M16.5 8.5a5 5 0 0 1 0 7M19 6a8.5 8.5 0 0 1 0 12" />
    </Svg>
  )
}

export function VolumeOffIcon() {
  return (
    <Svg size={20}>
      <path d="M4 9v6h4l5 4V5L8 9H4Z" />
      <path d="m16 9 5 6m0-6-5 6" />
    </Svg>
  )
}

export function MaximizeIcon() {
  return (
    <Svg size={19}>
      <path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />
    </Svg>
  )
}

export function ChevronLeftIcon() {
  return (
    <Svg size={24}>
      <path d="m14.5 5-6.5 7 6.5 7" />
    </Svg>
  )
}

export function ChevronRightIcon() {
  return (
    <Svg size={24}>
      <path d="m9.5 5 6.5 7-6.5 7" />
    </Svg>
  )
}

/** Gorro navideño (se coloca sobre el logo en Navidad). */
export function SantaHat({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 48 34" className={className} aria-hidden="true">
      <path d="M8 26c2-10 8-18 18-22 4 6 8 10 14 12-4 1-6 3-7 6" fill="#dc2626" />
      <rect x="6" y="24" width="30" height="8" rx="4" fill="#ffffff" />
      <circle cx="40" cy="14" r="5" fill="#ffffff" />
    </svg>
  )
}

export function SearchIcon() {
  return (
    <Svg size={20}>
      <circle cx="11" cy="11" r="7" />
      <path d="m20 20-3.8-3.8" />
    </Svg>
  )
}

export function CameraIcon() {
  return (
    <Svg size={20}>
      <path d="M4 8h2.5l1.5-2.5h8L17.5 8H20a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V9a1 1 0 0 1 1-1Z" />
      <circle cx="12" cy="14" r="3.5" />
    </Svg>
  )
}

export function HomeIcon() {
  return (
    <Svg size={22}>
      <path d="m4 11 8-7 8 7v9a1 1 0 0 1-1 1h-5v-6h-4v6H5a1 1 0 0 1-1-1Z" />
    </Svg>
  )
}

export function PlusIcon() {
  return (
    <Svg size={24}>
      <path d="M12 5v14M5 12h14" strokeWidth="2.2" />
    </Svg>
  )
}

export function TrashIcon() {
  return (
    <Svg size={21}>
      <path d="M4 7h16M9 7V5a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2m3 0-1 13a1 1 0 0 1-1 1H8a1 1 0 0 1-1-1L6 7" />
      <path d="M10 11v5M14 11v5" />
    </Svg>
  )
}

export function RestoreIcon() {
  return (
    <Svg size={20}>
      <path d="M3 12a9 9 0 1 0 2.6-6.3L3 8" />
      <path d="M3 3v5h5" />
    </Svg>
  )
}

export function ShareIcon() {
  return (
    <Svg size={20}>
      <circle cx="6" cy="12" r="2.5" />
      <circle cx="18" cy="6" r="2.5" />
      <circle cx="18" cy="18" r="2.5" />
      <path d="m8.2 10.8 7.6-3.6M8.2 13.2l7.6 3.6" />
    </Svg>
  )
}

export function CheckIcon() {
  return (
    <Svg size={18}>
      <path d="m4.5 12.5 5 5 10-11" strokeWidth="2.4" />
    </Svg>
  )
}

export function FolderPlusIcon() {
  return (
    <Svg size={20}>
      <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
      <path d="M12 10v6M9 13h6" strokeWidth="2" />
    </Svg>
  )
}

export type EmptyVariant = 'folder' | 'search' | 'trash' | 'favorites' | 'photos'

/** Ilustración de estado vacío por contexto, en trazo. */
export function EmptyArt({ variant = 'folder' }: { variant?: EmptyVariant }) {
  if (variant === 'search') {
    return (
      <svg viewBox="0 0 160 110" fill="none" stroke="currentColor" strokeWidth="3.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <circle cx="68" cy="52" r="30" opacity="0.9" />
        <path d="m92 76 30 24" strokeWidth="5" />
        <path d="M56 52h24M68 40v24" opacity="0.6" />
      </svg>
    )
  }
  if (variant === 'trash') {
    return (
      <svg viewBox="0 0 160 110" fill="none" stroke="currentColor" strokeWidth="3.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d="M40 36h80M62 36V24h36v12M50 44l6 52a8 8 0 0 0 8 7h32a8 8 0 0 0 8-7l6-52" opacity="0.9" />
        <path d="M68 58v28M80 58v28M92 58v28" opacity="0.6" />
      </svg>
    )
  }
  if (variant === 'favorites') {
    return (
      <svg viewBox="0 0 160 110" fill="none" stroke="currentColor" strokeWidth="3.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d="M80 18l16 34 37 5-27 26 7 37-33-18-33 18 7-37-27-26 37-5Z" opacity="0.9" />
        <path d="M44 92h72" strokeDasharray="1 10" strokeWidth="5" opacity="0.6" />
      </svg>
    )
  }
  if (variant === 'photos') {
    return (
      <svg viewBox="0 0 160 110" fill="none" stroke="currentColor" strokeWidth="3.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <rect x="28" y="28" width="104" height="68" rx="8" opacity="0.9" />
        <circle cx="54" cy="52" r="7" opacity="0.7" />
        <path d="m32 88 34-28 22 18 16-12 24 22" opacity="0.8" />
      </svg>
    )
  }
  return (
    <svg viewBox="0 0 160 110" fill="none" stroke="currentColor" strokeWidth="3.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M28 78V38a8 8 0 0 1 8-8h24l8 10h64a8 8 0 0 1 8 8v30" opacity="0.85" />
      <path d="M28 78h104a8 8 0 0 0 8-8v-6" />
      <path d="M52 62h56" strokeDasharray="1 10" strokeWidth="5" />
      <path d="M108 22a14 14 0 0 1 13.7 11A12 12 0 0 1 132 52h-12" opacity="0.7" />
    </svg>
  )
}

const ZIP_EXTS = ['zip', 'rar', '7z', 'tar', 'gz', 'bz2', 'xz']
const CODE_EXTS = ['js', 'ts', 'tsx', 'jsx', 'py', 'rs', 'css', 'html', 'htm', 'java', 'c', 'cpp', 'go', 'sh']
const SHEET_EXTS = ['csv', 'xls', 'xlsx', 'ods']
const TEXT_EXTS = ['txt', 'md', 'doc', 'docx', 'rtf', 'log', 'json', 'xml', 'ini', 'toml']

/** Elige icono (y color) según carpeta/tipo. El nombre nunca entra aquí. */
export function iconFor(item: FileInfo) {
  if (item.is_dir) return { node: <FolderIcon />, color: '#eab308', label: 'Carpeta' }
  const mime = item.mime ?? ''
  const ext = item.name.split('.').pop()?.toLowerCase() ?? ''
  if (mime.startsWith('image/')) return { node: <ImageIcon />, color: '#8b5cf6', label: 'Imagen' }
  if (mime.startsWith('video/')) return { node: <VideoIcon />, color: '#ec4899', label: 'Vídeo' }
  if (mime.startsWith('audio/')) return { node: <AudioIcon />, color: '#06b6d4', label: 'Audio' }
  if (mime === 'application/pdf' || ext === 'pdf') return { node: <PdfIcon />, color: '#ef4444', label: 'PDF' }
  if (mime === 'application/zip' || ZIP_EXTS.includes(ext)) return { node: <ZipIcon />, color: '#d97706', label: 'Archivo comprimido' }
  if (SHEET_EXTS.includes(ext) || mime.includes('spreadsheet') || mime === 'text/csv') return { node: <SheetIcon />, color: '#16a34a', label: 'Hoja de cálculo' }
  if (CODE_EXTS.includes(ext)) return { node: <CodeIcon />, color: '#2563eb', label: 'Código' }
  if (mime.startsWith('text/') || TEXT_EXTS.includes(ext)) return { node: <TextIcon />, color: '#64748b', label: 'Texto' }
  return { node: <FileIconArt />, color: '#64748b', label: 'Archivo' }
}
