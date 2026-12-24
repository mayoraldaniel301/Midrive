import { useEffect, useState } from 'react'
import { getDailySummary, type DailySummary, type FileInfo } from './api'
import { EmptyArt } from './icons'

function size(value: number) {
  if (value < 1024) return `${value} B`
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`
  return `${(value / (1024 * 1024)).toFixed(1)} MB`
}

function FileRow({ item, onOpen }: { item: FileInfo; onOpen: (item: FileInfo) => void }) {
  return (
    <button className="daily-file" type="button" onClick={() => onOpen(item)}>
      <span className="daily-file-icon" aria-hidden="true">{item.is_dir ? '📁' : '▣'}</span>
      <span className="daily-file-main">
        <strong>{item.name}</strong>
        <small>{item.is_dir ? 'Carpeta' : size(item.size)}</small>
      </span>
      <span aria-hidden="true">›</span>
    </button>
  )
}

export default function DailyView({ onOpen }: { onOpen: (item: FileInfo) => void }) {
  const [summary, setSummary] = useState<DailySummary | null>(null)
  const [error, setError] = useState('')

  useEffect(() => {
    let active = true
    getDailySummary()
      .then((value) => active && setSummary(value))
      .catch((err: unknown) => active && setError(err instanceof Error ? err.message : 'No se pudo cargar tu resumen'))
    return () => { active = false }
  }, [])

  if (error) return <p className="error-text daily-error" role="alert">{error}</p>
  if (!summary) return <p className="empty-state">Cargando tu resumen…</p>

  return (
    <main className="daily-view" aria-labelledby="daily-title">
      <header className="daily-head">
        <div>
          <p className="daily-kicker">MiDrive</p>
          <h1 id="daily-title">Tu día</h1>
          <p>Continúa donde lo dejaste y encuentra lo importante en segundos.</p>
        </div>
      </header>
      <div className="daily-grid">
        <section className="daily-card daily-card-wide" aria-labelledby="recent-title">
          <div className="daily-card-head"><h2 id="recent-title">Recientes</h2><span>{summary.recent.length}</span></div>
          {summary.recent.length ? summary.recent.slice(0, 6).map((item) => <FileRow item={item} onOpen={onOpen} key={item.id} />) : <div className="daily-empty-state"><EmptyArt variant="folder" /><p className="daily-empty">Todavía no has abierto archivos.</p></div>}
        </section>
        <section className="daily-card" aria-labelledby="favorite-title">
          <div className="daily-card-head"><h2 id="favorite-title">Favoritos</h2><span>{summary.favorites.length}</span></div>
          {summary.favorites.length ? summary.favorites.slice(0, 5).map((item) => <FileRow item={item} onOpen={onOpen} key={item.id} />) : <div className="daily-empty-state"><EmptyArt variant="favorites" /><p className="daily-empty">Marca archivos para tenerlos a mano.</p></div>}
        </section>
        <section className="daily-card" aria-labelledby="duplicate-title">
          <div className="daily-card-head"><h2 id="duplicate-title">Ahorra espacio</h2><span>{summary.duplicates.length}</span></div>
          {summary.duplicates.length ? summary.duplicates.slice(0, 3).map((group) => (
            <div className="daily-duplicate" key={group.sha256}>
              <strong>{group.count} copias iguales</strong>
              <small>{size(group.size)} cada una · {group.files[0]?.name}</small>
            </div>
          )) : <div className="daily-empty-state"><EmptyArt variant="folder" /><p className="daily-empty">No hay duplicados detectados.</p></div>}
        </section>
      </div>
    </main>
  )
}
