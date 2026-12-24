import { useEffect, useState } from 'react'
import { listAdminUsers, setUserQuota, type AdminUser } from './api'

export default function AdminView() {
  const [users, setUsers] = useState<AdminUser[]>([])
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(true)
  async function load() {
    setBusy(true)
    try { setUsers(await listAdminUsers()); setError('') }
    catch (e) { setError(e instanceof Error ? e.message : 'Acceso denegado') }
    finally { setBusy(false) }
  }
  useEffect(() => { void load() }, [])
  async function changeQuota(user: AdminUser) {
    const raw = window.prompt('Cuota en bytes (vacío = cuota global):', user.quota_bytes?.toString() ?? '')
    if (raw === null) return
    const quota = raw.trim() ? Number(raw) : null
    if (quota !== null && (!Number.isFinite(quota) || quota <= 0)) return
    await setUserQuota(user.id, quota)
    await load()
  }
  return <section className="settings-view admin-view" aria-label="Administración de cuentas">
    <h1>Administración de cuentas</h1>
    {busy && <p>Cargando cuentas…</p>}
    {error && <p className="error-text">{error}</p>}
    {users.map((user) => <article className="settings-card admin-user" key={user.id}>
      <div><strong>{user.username}</strong><small>{user.is_admin ? 'Administrador' : 'Usuario'} · {user.used_bytes} B usados</small></div>
      <button type="button" className="btn small" onClick={() => void changeQuota(user)}>Cuota: {user.quota_bytes ?? 'global'}</button>
    </article>)}
  </section>
}
