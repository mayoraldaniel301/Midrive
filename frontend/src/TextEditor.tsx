import { useEffect, useState } from 'react'
import { downloadUrl, listFileVersions, restoreFileVersion, saveTextContent, type FileInfo, type FileVersion } from './api'

function renderMarkdown(value: string) {
  return value.split(/\r?\n/).map((line, index) => {
    if (line.startsWith('# ')) return <h2 key={index}>{line.slice(2)}</h2>
    if (line.startsWith('## ')) return <h3 key={index}>{line.slice(3)}</h3>
    if (line.startsWith('- ')) return <li key={index}>{line.slice(2)}</li>
    return <p key={index}>{line || '\u00a0'}</p>
  })
}

export default function TextEditor({
  item,
  onClose,
  onSaved,
}: {
  item: FileInfo
  onClose: () => void
  onSaved: (item: FileInfo) => void
}) {
  const [value, setValue] = useState('')
  const [versions, setVersions] = useState<FileVersion[]>([])
  const [mode, setMode] = useState<'edit' | 'preview'>('edit')
  const [busy, setBusy] = useState(true)
  const [message, setMessage] = useState('')

  async function load() {
    setBusy(true)
    try {
      const [text, history] = await Promise.all([
        fetch(downloadUrl(item.id, true), { credentials: 'same-origin' }).then((response) => response.text()),
        listFileVersions(item.id),
      ])
      setValue(text)
      setVersions(history)
      setMessage('')
    } catch (error) {
      setMessage(error instanceof Error ? error.message : 'No se pudo cargar el archivo')
    } finally {
      setBusy(false)
    }
  }

  useEffect(() => { void load() }, [item.id])

  async function save() {
    setBusy(true)
    try {
      const updated = await saveTextContent(item.id, value)
      onSaved(updated)
      await load()
      setMessage('Guardado de forma segura')
    } catch (error) {
      setMessage(error instanceof Error ? error.message : 'No se pudo guardar')
      setBusy(false)
    }
  }

  async function restore(version: FileVersion) {
    if (!window.confirm(`¿Restaurar la versión ${version.version_no}?`)) return
    setBusy(true)
    try {
      await restoreFileVersion(item.id, version.id)
      await load()
      setMessage(`Versión ${version.version_no} restaurada`)
    } catch (error) {
      setMessage(error instanceof Error ? error.message : 'No se pudo restaurar')
      setBusy(false)
    }
  }

  return (
    <section className="text-editor" aria-label={`Editor de ${item.name}`}>
      <header className="text-editor-head">
        <div>
          <strong>Editar {item.name}</strong>
          <small>{versions.length}/5 versiones guardadas</small>
        </div>
        <div className="text-editor-actions">
          <button type="button" onClick={() => setMode('edit')} aria-pressed={mode === 'edit'}>Editar</button>
          <button type="button" onClick={() => setMode('preview')} aria-pressed={mode === 'preview'}>Vista previa</button>
          <button type="button" onClick={onClose}>Cerrar</button>
        </div>
      </header>
      {busy && !value ? <p>Cargando…</p> : mode === 'edit' ? (
        <textarea value={value} onChange={(event) => setValue(event.target.value)} aria-label="Contenido del archivo" spellCheck={false} />
      ) : (
        <article className="markdown-preview">{renderMarkdown(value)}</article>
      )}
      <footer className="text-editor-foot">
        <span role="status">{message}</span>
        {mode === 'edit' && <button type="button" className="primary-button" disabled={busy} onClick={() => void save()}>Guardar</button>}
      </footer>
      {versions.length > 0 && (
        <details className="version-list" open>
          <summary>Versiones anteriores ({versions.length})</summary>
          {versions.map((version) => (
            <div className="version-row" key={version.id}>
              <span>v{version.version_no} · {version.size} B</span>
              <button type="button" onClick={() => void restore(version)}>Restaurar</button>
            </div>
          ))}
        </details>
      )}
    </section>
  )
}
