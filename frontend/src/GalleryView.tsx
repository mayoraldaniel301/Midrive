import { useEffect, useMemo, useState } from 'react'
import {
  addAlbumItems,
  createAlbum,
  deleteAlbum,
  listAlbumPhotos,
  listAlbums,
  listPhotos,
  removeAlbumItem,
  type AlbumInfo,
  type PhotoInfo,
} from './api'
import { EmptyArt } from './icons'

function bytes(value: number) {
  if (value < 1024) return `${value} B`
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`
  return `${(value / (1024 * 1024)).toFixed(1)} MB`
}

function monthLabel(value: string) {
  if (!value) return 'Sin fecha'
  return new Intl.DateTimeFormat('es', { month: 'long', year: 'numeric' }).format(new Date(`${value}-01T00:00:00`))
}

export default function GalleryView() {
  const [photos, setPhotos] = useState<PhotoInfo[]>([])
  const [albums, setAlbums] = useState<AlbumInfo[]>([])
  const [activeAlbum, setActiveAlbum] = useState<string | null>(null)
  const [selected, setSelected] = useState<string[]>([])
  const [kind, setKind] = useState<'all' | 'image' | 'video'>('all')
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState('')
  const [newAlbum, setNewAlbum] = useState('')

  async function refresh() {
    setLoading(true)
    setError('')
    try {
      const [media, albumList] = await Promise.all([
        activeAlbum ? listAlbumPhotos(activeAlbum) : listPhotos(kind === 'all' ? undefined : { kind }),
        listAlbums(),
      ])
      setPhotos(media)
      setAlbums(albumList)
    } catch (err) {
      setError(err instanceof Error ? err.message : 'No se pudo cargar la galería')
    } finally {
      setLoading(false)
    }
  }

  useEffect(() => { void refresh() }, [activeAlbum, kind])

  const grouped = useMemo(() => {
    const groups = new Map<string, PhotoInfo[]>()
    for (const photo of photos) groups.set(photo.month, [...(groups.get(photo.month) ?? []), photo])
    return [...groups.entries()]
  }, [photos])

  function toggle(id: string) {
    setSelected((current) => current.includes(id) ? current.filter((value) => value !== id) : [...current, id])
  }

  async function makeAlbum() {
    const name = newAlbum.trim()
    if (!name) return
    try {
      await createAlbum(name)
      setNewAlbum('')
      await refresh()
    } catch (err) {
      setError(err instanceof Error ? err.message : 'No se pudo crear el álbum')
    }
  }

  async function removeSelected() {
    if (!activeAlbum) return
    try {
      await Promise.all(selected.map((id) => removeAlbumItem(activeAlbum, id)))
      setSelected([])
      await refresh()
    } catch (err) {
      setError(err instanceof Error ? err.message : 'No se pudieron quitar las fotos')
    }
  }

  async function removeAlbum(id: string) {
    if (!window.confirm('¿Eliminar este álbum? Los archivos no se borrarán.')) return
    await deleteAlbum(id)
    if (activeAlbum === id) setActiveAlbum(null)
    await refresh()
  }

  // Solo animamos la entrada de las 12 primeras fotos: con miles en la
  // galería, animarlas todas gastaría batería y bloquearía el hilo.
  const animatedIds = new Set(grouped.flatMap(([, entries]) => entries).slice(0, 12).map((photo) => photo.id))

  return (
    <section className="gallery" aria-labelledby="gallery-title">
      <header className="gallery-head">
        <div>
          <h1 id="gallery-title">Fotos</h1>
          <p>Tu galería privada, agrupada por fecha.</p>
        </div>
        <div className="gallery-actions">
          <label>
            <span className="sr-only">Tipo de contenido</span>
            <select value={kind} onChange={(event) => setKind(event.target.value as typeof kind)}>
              <option value="all">Fotos y vídeos</option>
              <option value="image">Solo fotos</option>
              <option value="video">Solo vídeos</option>
            </select>
          </label>
          <input value={newAlbum} onChange={(event) => setNewAlbum(event.target.value)} placeholder="Nombre del álbum" aria-label="Nombre del álbum" />
          <button type="button" className="primary-button" onClick={() => void makeAlbum()}>Crear álbum</button>
        </div>
      </header>
      <div className="gallery-layout">
        <aside className="album-sidebar" aria-label="Álbumes">
          <button type="button" className={!activeAlbum ? 'album-link active' : 'album-link'} onClick={() => setActiveAlbum(null)}>
            Toda la galería <strong>{photos.length}</strong>
          </button>
          {albums.map((album) => (
            <div className="album-row" key={album.id}>
              <button type="button" className={activeAlbum === album.id ? 'album-link active' : 'album-link'} onClick={() => setActiveAlbum(album.id)}>
                {album.name} <strong>{album.count}</strong>
              </button>
              <button type="button" className="icon-button" aria-label={`Eliminar álbum ${album.name}`} onClick={() => void removeAlbum(album.id)}>×</button>
            </div>
          ))}
        </aside>
        <div className="gallery-content">
          {selected.length > 0 && (
            <div className="gallery-selection" role="status">
              <span>{selected.length} seleccionada(s)</span>
              {!activeAlbum && albums.length > 0 && <select defaultValue="" onChange={(event) => { if (event.target.value) void addAlbumItems(event.target.value, selected).then(() => setSelected([])) }} aria-label="Añadir a un álbum">
                <option value="">Añadir al álbum…</option>
                {albums.map((album) => <option value={album.id} key={album.id}>{album.name}</option>)}
              </select>}
              {activeAlbum && <button type="button" onClick={() => void removeSelected()}>Quitar del álbum</button>}
              <button type="button" onClick={() => setSelected([])}>Cancelar</button>
            </div>
          )}
          {error && <p className="error-text" role="alert">{error}</p>}
          {loading ? <p className="empty-state">Cargando galería…</p> : grouped.length === 0 ? <p className="empty-state"><EmptyArt variant="photos" />Aún no hay fotos o vídeos.</p> : grouped.map(([month, entries]) => (
            <section className="gallery-month" key={month}>
              <h2>{monthLabel(month)}</h2>
              <div className="photo-grid">
                {entries.map((photo) => {
                  const video = photo.mime?.startsWith('video/')
                  return <button type="button" className={`photo-card${selected.includes(photo.id) ? ' selected' : ''}${animatedIds.has(photo.id) ? '' : ' no-anim'}`} key={photo.id} onClick={() => toggle(photo.id)} aria-pressed={selected.includes(photo.id)}>
                    {video ? <span className="video-placeholder" aria-label="Vídeo">▶</span> : <img src={photo.thumbnail_url} alt={photo.name} loading="lazy" />}
                    <span className="photo-caption"><strong>{photo.name}</strong><small>{bytes(photo.size)}</small></span>
                  </button>
                })}
              </div>
            </section>
          ))}
        </div>
      </div>
    </section>
  )
}
