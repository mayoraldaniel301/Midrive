// Página pública de un enlace compartido (/s/<token>): sin login, solo
// para ese archivo. Si hay contraseña, pide desbloquear antes de mostrar
// nada (el backend ni siquiera revela el nombre en ese caso).

import { useEffect, useState } from 'react'
import {
  ApiError,
  getPublicMeta,
  publicDownloadUrl,
  unlockShare,
  type PublicMeta,
} from './api'
import { FileIconArt, ImageIcon, LogoMark, PdfIcon, SantaHat, VideoIcon, AudioIcon } from './icons'
import { loadSeasonPref, resolveSeason } from './season'
import { Button as ArcButton } from '@/components/arc/button/button'

type Kind = 'image' | 'video' | 'audio' | 'pdf' | 'text' | 'other'

function kindOf(meta: PublicMeta): Kind {
  const mime = meta.mime ?? ''
  const ext = (meta.name ?? '').split('.').pop()?.toLowerCase() ?? ''
  if (mime.startsWith('image/')) return 'image'
  if (mime.startsWith('video/')) return 'video'
  if (mime.startsWith('audio/')) return 'audio'
  if (mime === 'application/pdf' || ext === 'pdf') return 'pdf'
  const textExts = ['txt', 'md', 'json', 'log', 'csv', 'xml', 'html', 'htm', 'js', 'ts', 'py', 'rs', 'css', 'ini', 'toml']
  if (mime.startsWith('text/') || textExts.includes(ext)) return 'text'
  return 'other'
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

export default function SharePage({ token }: { token: string }) {
  const season = resolveSeason(loadSeasonPref())
  const logoHat = (
    <span className="logo-wrap">
      <LogoMark size={76} />
      {season === 'navidad' && <SantaHat className="logo-hat" />}
    </span>
  )
  const [meta, setMeta] = useState<PublicMeta | null>(null)
  const [error, setError] = useState('')
  const [password, setPassword] = useState('')
  const [pwError, setPwError] = useState('')
  const [busy, setBusy] = useState(false)
  const [text, setText] = useState('')

  async function load() {
    try {
      setMeta(await getPublicMeta(token))
      setError('')
    } catch (err) {
      setMeta(null)
      setError(
        err instanceof ApiError && err.status === 404
          ? 'Este enlace no es válido o ha caducado.'
          : 'No se pudo cargar el enlace. Comprueba tu conexión e inténtalo de nuevo.',
      )
    }
  }

  useEffect(() => {
    void load()
    // Solo al montar (token fijo por URL).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [token])

  const kind = meta?.name ? kindOf(meta) : 'other'

  useEffect(() => {
    if (!meta?.name || kind !== 'text') return
    let alive = true
    fetch(publicDownloadUrl(token, true), { credentials: 'same-origin' })
      .then((r) => r.text())
      .then((t) => alive && setText(t.slice(0, 2_000_000)))
      .catch(() => alive && setText('(no se pudo leer el archivo)'))
    return () => {
      alive = false
    }
  }, [meta, kind, token])

  async function submitUnlock(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault()
    setPwError('')
    setBusy(true)
    try {
      await unlockShare(token, password)
      await load()
    } catch (err) {
      setPwError(err instanceof ApiError ? err.message : 'Contraseña incorrecta')
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="login-screen">
      <div className="login-visual" aria-hidden="true">
        <div className="login-visual-inner">
          {logoHat}
          <p className="login-visual-title">MiDrive</p>
          <p className="login-visual-slogan">Tus archivos, en tu SSD</p>
          {season === 'navidad' && <p className="login-visual-greeting">¡Feliz Navidad!</p>}
        </div>
      </div>
      <div className="login-form-side">
      <div className="login-card">
        <div className="login-logo">{logoHat}MiDrive</div>
        <p className="login-sub">Archivo compartido contigo</p>

        {error && (
          <>
            <p className="error-text" role="alert">{error}</p>
            <ArcButton variant="secondary" size="lg" type="button" onClick={() => void load()} className="w-full">
              Reintentar
            </ArcButton>
          </>
        )}

        {!error && !meta && <p className="login-sub">Cargando…</p>}

        {meta && !meta.name && (
          <form onSubmit={submitUnlock} style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <p className="login-sub">Este enlace está protegido por contraseña.</p>
            <label>
              Contraseña
              <input
                type="password"
                required
                autoComplete="current-password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
              />
            </label>
            <p className="error-text" role="alert">{pwError}</p>
            <ArcButton type="submit" size="lg" loading={busy} disabled={busy} className="w-full">
              Desbloquear
            </ArcButton>
          </form>
        )}

        {meta?.name && (
          <>
            <div className="share-preview">
              {kind === 'image' && <img src={publicDownloadUrl(token, true)} alt={meta.name} />}
              {kind === 'video' && (
                <video src={publicDownloadUrl(token, true)} controls playsInline preload="metadata" />
              )}
              {kind === 'audio' && <audio src={publicDownloadUrl(token, true)} controls preload="metadata" />}
              {kind === 'pdf' && <iframe src={publicDownloadUrl(token, true)} title={meta.name} />}
              {kind === 'text' && (
                <pre className="share-text-preview">{text}</pre>
              )}
              {kind === 'other' && (
                <span className="share-icon">
                  {meta.mime === 'application/pdf' ? <PdfIcon /> : mimeIcon(meta)}
                </span>
              )}
            </div>
            <div style={{ textAlign: 'center' }}>
              <div style={{ fontWeight: 700, fontSize: '1.05rem', overflowWrap: 'anywhere' }}>{meta.name}</div>
              {typeof meta.size === 'number' && (
                <div className="login-sub">{formatSize(meta.size)}</div>
              )}
            </div>
            <a
              className="btn primary big"
              href={publicDownloadUrl(token)}
              download={meta.name}
              style={{ textDecoration: 'none' }}
            >
              Descargar
            </a>
          </>
        )}
      </div>
      </div>
    </section>
  )
}

function mimeIcon(meta: PublicMeta) {
  const mime = meta.mime ?? ''
  if (mime.startsWith('image/')) return <ImageIcon />
  if (mime.startsWith('video/')) return <VideoIcon />
  if (mime.startsWith('audio/')) return <AudioIcon />
  return <FileIconArt />
}
