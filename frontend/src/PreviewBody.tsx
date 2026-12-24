import { useRef, useState } from 'react'
import { downloadUrl, type FileInfo } from './api'
import { MaximizeIcon, PauseIcon, PlayIcon, VolumeIcon, VolumeOffIcon } from './icons'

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

function MediaPlayer({ kind, src }: { kind: 'video' | 'audio'; src: string }) {
  const mediaRef = useRef<HTMLVideoElement | HTMLAudioElement | null>(null)
  const wrapRef = useRef<HTMLDivElement | null>(null)
  const [playing, setPlaying] = useState(false)
  const [cur, setCur] = useState(0)
  const [dur, setDur] = useState(0)
  const [muted, setMuted] = useState(false)
  const fmt = (s: number) => {
    if (!Number.isFinite(s) || s < 0) s = 0
    return `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`
  }
  const togglePlay = () => {
    const m = mediaRef.current
    if (!m) return
    if (m.paused) void m.play().catch(() => {})
    else m.pause()
  }
  const toggleMute = () => {
    const m = mediaRef.current
    if (!m) return
    m.muted = !m.muted
    setMuted(m.muted)
  }
  const goFullscreen = () => {
    const w = wrapRef.current as (HTMLElement & { requestFullscreen?: () => Promise<void> }) | null
    void w?.requestFullscreen?.().catch(() => {})
  }
  const mediaProps = {
    src,
    preload: 'metadata' as const,
    onPlay: () => setPlaying(true),
    onPause: () => setPlaying(false),
    onTimeUpdate: () => setCur(mediaRef.current?.currentTime ?? 0),
    onLoadedMetadata: () => setDur(mediaRef.current?.duration ?? 0),
    onEnded: () => setPlaying(false),
  }
  return (
    <div className="media-player" ref={wrapRef}>
      {kind === 'video' ? (
        <video key={src} ref={mediaRef as React.RefObject<HTMLVideoElement>} playsInline {...mediaProps} />
      ) : (
        <audio key={src} ref={mediaRef as React.RefObject<HTMLAudioElement>} {...mediaProps} />
      )}
      <div className="media-controls">
        <button type="button" className="icon-btn" aria-label={playing ? 'Pausar' : 'Reproducir'} onClick={togglePlay}>
          {playing ? <PauseIcon /> : <PlayIcon />}
        </button>
        <input
          type="range"
          className="media-seek"
          min={0}
          max={dur || 0}
          step={0.1}
          value={cur}
          aria-label="Progreso"
          onChange={(e) => {
            const v = Number(e.target.value)
            setCur(v)
            if (mediaRef.current) mediaRef.current.currentTime = v
          }}
        />
        <span className="media-time">{fmt(cur)} / {fmt(dur)}</span>
        <button type="button" className="icon-btn" aria-label={muted ? 'Activar sonido' : 'Silenciar'} onClick={toggleMute}>
          {muted ? <VolumeOffIcon /> : <VolumeIcon />}
        </button>
        {kind === 'video' && (
          <button type="button" className="icon-btn" aria-label="Pantalla completa" onClick={goFullscreen}>
            <MaximizeIcon />
          </button>
        )}
      </div>
    </div>
  )
}

export default function PreviewBody({
  item,
  text,
  onDownload,
  src: source,
  zoom = 1,
  pan = { x: 0, y: 0 },
}: {
  item: FileInfo
  text: string
  onDownload: () => void
  src?: string | null
  zoom?: number
  pan?: { x: number; y: number }
}) {
  const url = source || downloadUrl(item.id, true)
  switch (previewKind(item)) {
    case 'image':
      return (
        <img key={item.id} src={url} alt={item.name} className={zoom > 1 ? 'zoomable' : undefined}
          style={{ transform: `scale(${zoom}) translate(${pan.x}px, ${pan.y}px)` }} />
      )
    case 'video':
      return <MediaPlayer key={item.id} kind="video" src={url} />
    case 'audio':
      return <MediaPlayer key={item.id} kind="audio" src={url} />
    case 'pdf':
      return <iframe key={item.id} src={url} title={item.name} />
    case 'text':
      return <pre>{text}</pre>
    default:
      return (
        <div className="preview-fallback">
          <p>No hay vista previa para este tipo de archivo.</p>
          <button className="btn primary" type="button" onClick={onDownload}>Descargar</button>
        </div>
      )
  }
}
