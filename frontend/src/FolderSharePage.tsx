import { useEffect, useState } from 'react'
import { getPublicFolderFiles, getPublicFolderMeta, publicFolderDownloadUrl, unlockPublicFolder, type PublicFolderEntry } from './api'

function size(value: number) {
  if (value < 1024) return `${value} B`
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`
  return `${(value / (1024 * 1024)).toFixed(1)} MB`
}

export default function FolderSharePage({ token }: { token: string }) {
  const [name, setName] = useState('')
  const [count, setCount] = useState<number | null>(null)
  const [entries, setEntries] = useState<PublicFolderEntry[]>([])
  const [password, setPassword] = useState('')
  const [locked, setLocked] = useState(false)
  const [error, setError] = useState('')

  async function load() {
    try {
      const meta = await getPublicFolderMeta(token)
      setName(meta.name ?? '')
      setCount(meta.file_count)
      setLocked(meta.requires_password)
      if (!meta.requires_password) setEntries(await getPublicFolderFiles(token))
      setError('')
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Este enlace no es válido o ha caducado.')
    }
  }

  useEffect(() => { void load() }, [token])

  async function unlock(event: React.FormEvent) {
    event.preventDefault()
    try {
      await unlockPublicFolder(token, password)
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
        <h1>{name || 'Carpeta compartida'}</h1>
        {error && <p className="error-text" role="alert">{error}</p>}
        {locked ? (
          <form onSubmit={(event) => void unlock(event)}>
            <label>Contraseña<input type="password" autoComplete="current-password" value={password} onChange={(event) => setPassword(event.target.value)} required /></label>
            <button type="submit" className="primary-button">Desbloquear</button>
          </form>
        ) : (
          <>
            {count !== null && <p>{count} archivo(s) en esta carpeta (solo lectura).</p>}
            <ul className="shared-folder-list">
              {entries.map((entry) => (
                <li key={entry.id} className={entry.is_dir ? 'shared-folder-dir' : ''}>
                  {entry.is_dir ? (
                    <span>📁 {entry.path}/</span>
                  ) : (
                    <a href={publicFolderDownloadUrl(token, entry.id)} download={entry.name}>{entry.path}</a>
                  )}
                  {!entry.is_dir && <span> · {size(entry.size)}</span>}
                </li>
              ))}
            </ul>
            {!error && entries.length === 0 && <p>Esta carpeta está vacía.</p>}
          </>
        )}
      </div>
    </main>
  )
}
