import { useEffect, useState } from 'react'
import { getPublicAlbumMeta, getPublicAlbumPhotos, unlockPublicAlbum, type PhotoInfo } from './api'

export default function AlbumSharePage({ token }: { token: string }) {
  const [name, setName] = useState('')
  const [photos, setPhotos] = useState<PhotoInfo[]>([])
  const [password, setPassword] = useState('')
  const [locked, setLocked] = useState(false)
  const [error, setError] = useState('')

  async function load() {
    try {
      const meta = await getPublicAlbumMeta(token)
      setName(meta.name)
      setLocked(meta.requires_password)
      if (!meta.requires_password) setPhotos(await getPublicAlbumPhotos(token))
      setError('')
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Este enlace no es válido o ha caducado.')
    }
  }

  useEffect(() => { void load() }, [token])

  async function unlock(event: React.FormEvent) {
    event.preventDefault()
    try {
      await unlockPublicAlbum(token, password)
      setPassword('')
      await load()
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Contraseña incorrecta')
    }
  }

  return (
    <main className="album-share-page">
      <div className="album-share-card">
        <p className="login-logo">MiDrive</p>
        <h1>{name || 'Álbum compartido'}</h1>
        {error && <p className="error-text" role="alert">{error}</p>}
        {locked ? (
          <form onSubmit={(event) => void unlock(event)}>
            <label>Contraseña<input type="password" autoComplete="current-password" value={password} onChange={(event) => setPassword(event.target.value)} required /></label>
            <button type="submit" className="primary-button">Desbloquear</button>
          </form>
        ) : (
          <div className="shared-photo-grid">
            {photos.map((photo) => <img key={photo.id} src={photo.thumbnail_url} alt={photo.name} loading="lazy" />)}
            {!error && photos.length === 0 && <p>Este álbum no contiene fotos.</p>}
          </div>
        )}
      </div>
    </main>
  )
}
