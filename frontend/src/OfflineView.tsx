import { useMemo } from 'react'
import type { OfflineEntry } from './offlineStore'

interface Props {
  entries: OfflineEntry[]
  used: number
  limit: number
  progress: number | null
  formatSize: (bytes: number) => string
  onOpen: (entry: OfflineEntry) => void
  onRemove: (entry: OfflineEntry) => void
}

export default function OfflineView({ entries, used, limit, progress, formatSize, onOpen, onRemove }: Props) {
  const sorted = useMemo(
    () => [...entries].sort((a, b) => a.path.localeCompare(b.path, 'es')),
    [entries],
  )
  const pct = limit > 0 ? Math.min(100, (used / limit) * 100) : 0
  return (
    <section className="offline-library" aria-labelledby="offline-title">
      <div className="offline-library-head">
        <div>
          <h2 id="offline-title">Sin conexión</h2>
          <p className="confirm-text">
            {formatSize(used)} usados de {formatSize(limit)} disponibles en este dispositivo.
          </p>
        </div>
        <div className="offline-storage" role="progressbar" aria-label="Espacio sin conexión usado" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100}>
          <span style={{ width: `${pct}%` }} />
        </div>
      </div>
      {progress !== null && (
        <p className="confirm-text" role="status">Guardando contenido sin conexión: {progress}%</p>
      )}
      {sorted.length === 0 ? (
        <div className="empty-state">
          <h3>Aún no hay archivos guardados</h3>
          <p>Usa el menú de un archivo o carpeta y elige «Guardar para usar sin conexión».</p>
        </div>
      ) : (
        <ul className="offline-list">
          {sorted.map((entry) => (
            <li key={entry.key} className="offline-entry">
              <button type="button" className="offline-entry-open" onClick={() => onOpen(entry)}>
                <strong>{entry.item.name}</strong>
                <span>{entry.path}{entry.item.is_dir ? ' · carpeta' : ` · ${formatSize(entry.item.size)}`}</span>
              </button>
              <button type="button" className="btn small danger-ghost" onClick={() => onRemove(entry)}>
                Quitar
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}
