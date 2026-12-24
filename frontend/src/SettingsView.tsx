import { Button as ArcButton } from '@/components/arc/button/button'
import { Tabs, TabsList, TabsTrigger } from '@/components/arc/tabs/tabs'
import { Select } from '@/components/arc/select/select'
import { useState } from 'react'
import { LockIcon } from './icons'
import { scheduleBackup, testRestoreBackup } from './api'
import type { ActivityOut, FileInfo, SessionOut, TypeUsage } from './api'

export default function SettingsView(props: Record<string, any>) {
  const { tbStatus, tbTokenLabel, formatSize, resyncTerabox, showToast, loadSettings, handleError, restoreFromTerabox, themePref, setThemePref, animPref, setAnimPref, seasonPref, setSeasonPref, SEASON_LABELS, resolvedSeason, twofaStatus, setupData, setupPw, setSetupPw, do2faSetup, qrSrc, enableCodeVal, setEnableCodeVal, do2faEnable, setSetupData, newCodes, setNewCodes, regenPw, setRegenPw, do2faRegen, disPw, setDisPw, disCode, setDisCode, do2faDisable, integrityStatus, doIntegrityRun, submitChangePassword, pwCurrent, setPwCurrent, pwNew, setPwNew, pwRepeat, setPwRepeat, sessionsList, formatDate, doLogout, revokeSession, byTypeList, activityList, activityLabel, user, health, offlineLimit, setOfflineLimit, offlineUsage } = props
  return (
    <div className="settings-view">
      <section className="settings-card">
        <h3>TeraBox (copia en la nube)</h3>
        {!tbStatus?.enabled ? (
          <p className="confirm-text">
            Desactivado: tu SSD es el único almacenamiento y la app funciona igual. Para activarlo,
            rellena config.toml [terabox] y terabox.secrets.toml (ver README).
          </p>
        ) : (
          <>
            <p className="confirm-text">
              Modo {tbStatus.mode === 'overflow' ? 'desbordamiento (mueve al llenarse el SSD)' : 'espejo (copia en segundo plano)'}
              {' · '}Estado: <strong>{tbTokenLabel}</strong>
            </p>
            {tbStatus.space ? (
              <p className="confirm-text">
                En TeraBox: <strong>{formatSize(tbStatus.space.used_bytes)}</strong> de{' '}
                {formatSize(tbStatus.space.total_bytes)} ({formatSize(tbStatus.space.free_bytes)} libres).
                Es un espacio aparte del SSD: no se suman.
              </p>
            ) : (
              <p className="confirm-text">
                Sin datos de espacio de TeraBox ahora mismo (la API no responde; lo local sigue funcionando).
              </p>
            )}
            <p className="confirm-text">
              Sincronizados: {tbStatus.synced_files ?? 0} · En la nube (solo allí): {tbStatus.moved_files ?? 0} ·
              Pendientes: {tbStatus.pending_files ?? 0} · Con error: {tbStatus.error_files ?? 0}
            </p>
            <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <ArcButton
                variant="primary"
                size="sm"
                type="button"
                onClick={() => {
                  void resyncTerabox()
                    .then((r: { queued: number }) => {
                      showToast(`Encolados ${r.queued} archivo(s)`)
                      void loadSettings()
                    })
                    .catch((err: unknown) => handleError(err, 'No se pudo resincronizar'))
                }}
              >
                Resincronizar ahora
              </ArcButton>
              <ArcButton
                variant="secondary"
                size="sm"
                type="button"
                onClick={() => {
                  void restoreFromTerabox()
                    .then((r: { queued: number }) => {
                      showToast(`Restaurando ${r.queued} archivo(s) desde TeraBox`)
                      void loadSettings()
                    })
                    .catch((err: unknown) => handleError(err, 'No se pudo restaurar desde TeraBox'))
                }}
              >
                Restaurar desde TeraBox
              </ArcButton>
            </div>
            <p className="season-hint">
              Es almacenamiento de un tercero (cifrado en tu PC antes de subir): sus condiciones
              pueden cambiar y el espacio gratis reducirse. No es tu única copia.
            </p>
          </>
        )}
      </section>

      <section className="settings-card">
        <h3>Estado de MiDrive</h3>
        <p className="confirm-text">
          Tiempo encendido: <strong>{health ? `${Math.floor((health.uptime_seconds ?? 0) / 3600)} h ${Math.floor(((health.uptime_seconds ?? 0) % 3600) / 60)} min` : 'Sin conexión'}</strong>
        </p>
        <p className="confirm-text">
          Última copia de seguridad: <strong>{health?.last_backup_at ? formatDate(health.last_backup_at) : 'No registrada'}</strong>
        </p>
        <RestoreTestButton showToast={showToast} handleError={handleError} />
        {health?.backup_stale && (
          <p className="confirm-text" role="alert" style={{ color: 'var(--danger)', fontWeight: 700 }}>
            ⚠ Tu última copia tiene más de 7 días{health.backup_age_days ? ` (${health.backup_age_days} días)` : ''}. Haz una copia pronto.
          </p>
        )}
        <BackupWizard showToast={showToast} handleError={handleError} />
        <p className="confirm-text">
          Disco: <strong>{health ? `${formatSize(health.disk_free_bytes)} libres de ${formatSize(health.disk_total_bytes)}` : 'No disponible'}</strong>
        </p>
        <label className="field">
          <span>Límite sin conexión</span>
          <select
            className="sort-select"
            value={offlineLimit}
            aria-label="Límite de almacenamiento sin conexión"
            onChange={(e) => setOfflineLimit(Number(e.target.value))}
          >
            <option value={256 * 1024 * 1024}>256 MB</option>
            <option value={512 * 1024 * 1024}>512 MB</option>
            <option value={1024 * 1024 * 1024}>1 GB</option>
            <option value={2 * 1024 * 1024 * 1024}>2 GB</option>
          </select>
        </label>
        <p className="season-hint">Guardado en este dispositivo: {formatSize(offlineUsage)}</p>
      </section>

      <section className="settings-card">
        <h3>Apariencia</h3>
        <div className="appearance-row">
          <span className="confirm-text" style={{ fontWeight: 700, color: 'var(--text)' }}>Tema</span>
          <Tabs
            value={themePref}
            onValueChange={(v) => setThemePref(v as 'light' | 'dark' | 'system')}
            aria-label="Tema claro u oscuro"
          >
            <TabsList aria-label="Tema claro u oscuro">
              <TabsTrigger value="light">Claro</TabsTrigger>
              <TabsTrigger value="dark">Oscuro</TabsTrigger>
              <TabsTrigger value="system">Automático</TabsTrigger>
            </TabsList>
          </Tabs>
        </div>
        <div className="appearance-row">
          <span className="confirm-text" style={{ fontWeight: 700, color: 'var(--text)' }}>Animaciones</span>
          <Tabs
            value={animPref}
            onValueChange={(v) => setAnimPref(v as 'full' | 'reduced' | 'off')}
            aria-label="Animaciones: completas, reducidas o desactivadas"
          >
            <TabsList aria-label="Animaciones: completas, reducidas o desactivadas">
              <TabsTrigger value="full">Completas</TabsTrigger>
              <TabsTrigger value="reduced">Reducidas</TabsTrigger>
              <TabsTrigger value="off">Desactivadas</TabsTrigger>
            </TabsList>
          </Tabs>
        </div>
        <div className="appearance-row">
          <Select
            label="Tema de temporada"
            value={seasonPref}
            onValueChange={(v) => setSeasonPref(v as import('./season').SeasonPref)}
            options={[
              { value: 'auto', label: 'Automático (según la fecha)' },
              { value: 'navidad', label: 'Navidad' },
              { value: 'invierno', label: 'Invierno' },
              { value: 'primavera', label: 'Primavera' },
              { value: 'verano', label: 'Verano' },
              { value: 'otono', label: 'Otoño' },
              { value: 'off', label: 'Desactivado (tema normal)' },
            ]}
          />
          <p className="season-hint">
            {seasonPref === 'off'
              ? 'Sin tema de temporada: diseño normal todo el año.'
              : `Ahora: ${SEASON_LABELS[resolvedSeason as import('./season').Season]}`}
          </p>
        </div>
      </section>

      <section className="settings-card">
        <h3>Doble factor (2FA)</h3>
        {!twofaStatus?.enabled ? (
          <>
            <p className="confirm-text">
              Protege tu cuenta con códigos de una app autenticadora (Google/Microsoft Authenticator…).{' '}
              {twofaStatus?.pending ? 'Tienes una configuración pendiente de confirmar.' : ''}
            </p>
            {!setupData ? (
              <>
                <div className="field">
                  <label htmlFor="2fa-setup-pw">Tu contraseña actual</label>
                  <div className="field-control">
                    <LockIcon />
                    <input
                      id="2fa-setup-pw"
                      type="password"
                      autoComplete="current-password"
                      value={setupPw}
                      onChange={(e) => setSetupPw(e.target.value)}
                    />
                  </div>
                </div>
                <div>
                  <ArcButton variant="primary" type="button" disabled={!setupPw} onClick={() => void do2faSetup()}>
                    Generar código QR
                  </ArcButton>
                </div>
              </>
            ) : (
              <>
                <p className="confirm-text">Escanea este QR con tu app autenticadora:</p>
                {qrSrc && <img className="qr-img" src={qrSrc} alt="Código QR para configurar el 2FA" width={220} height={220} />}
                <p className="confirm-text">
                  O escribe este secreto: <code>{setupData.secret}</code>
                </p>
                <p className="confirm-text">
                  <strong>Guarda estos 8 códigos de recuperación</strong> en un sitio seguro; solo se muestran ahora:
                </p>
                <ul className="recovery-codes">
                  {setupData.recovery_codes.map((c: string) => (
                    <li key={c}><code>{c}</code></li>
                  ))}
                </ul>
                <div className="field">
                  <label htmlFor="2fa-enable-code">Código de 6 dígitos</label>
                  <div className="field-control">
                    <LockIcon />
                    <input
                      id="2fa-enable-code"
                      type="text"
                      inputMode="numeric"
                      autoComplete="one-time-code"
                      autoCapitalize="none"
                      autoCorrect="off"
                      value={enableCodeVal}
                      onChange={(e) => setEnableCodeVal(e.target.value)}
                    />
                  </div>
                </div>
                <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                  <ArcButton variant="primary" type="button" disabled={!enableCodeVal} onClick={() => void do2faEnable()}>
                    Confirmar activación
                  </ArcButton>
                  <ArcButton variant="secondary" type="button" onClick={() => setSetupData(null)}>
                    Cancelar
                  </ArcButton>
                </div>
              </>
            )}
          </>
        ) : (
          <>
            <p className="confirm-text">
              Activado: al entrar te pediremos un código de la app o uno de recuperación.
            </p>
            {newCodes && (
              <>
                <p className="confirm-text">
                  <strong>Nuevos códigos de recuperación</strong> (guárdalos ahora; los anteriores ya no valen):
                </p>
                <ul className="recovery-codes">
                  {newCodes.map((c: string) => (
                    <li key={c}><code>{c}</code></li>
                  ))}
                </ul>
                <div>
                  <ArcButton variant="secondary" size="sm" type="button" onClick={() => setNewCodes(null)}>
                    Ya los he guardado
                  </ArcButton>
                </div>
              </>
            )}
            <div className="field">
              <label htmlFor="2fa-regen-pw">Contraseña actual (códigos nuevos)</label>
              <div className="field-control">
                <LockIcon />
                <input
                  id="2fa-regen-pw"
                  type="password"
                  autoComplete="current-password"
                  value={regenPw}
                  onChange={(e) => setRegenPw(e.target.value)}
                />
              </div>
            </div>
            <div>
              <ArcButton variant="secondary" type="button" disabled={!regenPw} onClick={() => void do2faRegen()}>
                Generar códigos nuevos
              </ArcButton>
            </div>
            <div className="field">
              <label htmlFor="2fa-dis-pw">Contraseña actual (desactivar)</label>
              <div className="field-control">
                <LockIcon />
                <input
                  id="2fa-dis-pw"
                  type="password"
                  autoComplete="current-password"
                  value={disPw}
                  onChange={(e) => setDisPw(e.target.value)}
                />
              </div>
            </div>
            <div className="field">
              <label htmlFor="2fa-dis-code">Código (app o recuperación)</label>
              <div className="field-control">
                <LockIcon />
                <input
                  id="2fa-dis-code"
                  type="text"
                  inputMode="numeric"
                  autoCapitalize="none"
                  autoCorrect="off"
                  value={disCode}
                  onChange={(e) => setDisCode(e.target.value)}
                />
              </div>
            </div>
            <div>
              <ArcButton variant="danger" type="button" disabled={!disPw || !disCode} onClick={() => void do2faDisable()}>
                Desactivar 2FA
              </ArcButton>
            </div>
          </>
        )}
      </section>

      <section className="settings-card">
        <h3>Integridad de archivos</h3>
        <p className="confirm-text">
          {integrityStatus
            ? `Comprobados ${integrityStatus.checked} · correctos ${integrityStatus.ok} · faltantes ${integrityStatus.missing} · corruptos ${integrityStatus.corrupt}`
            : 'Sin comprobación todavía. Se ejecuta sola cada 24 h (configurable) o pulsa el botón.'}
        </p>
        {integrityStatus && integrityStatus.issues.length > 0 && (
          <ul className="dup-files">
            {integrityStatus.issues.map((f: FileInfo) => (
              <li key={f.id}>
                <span className="dup-name">{f.name}</span>
                <span className={`cloud-badge ${f.integrity_status === 'missing' ? 'error' : 'moved'}`}>
                  {f.integrity_status === 'missing' ? 'Falta el archivo' : 'Corrupto (SHA-256 no coincide)'}
                </span>
              </li>
            ))}
          </ul>
        )}
        <div>
          <ArcButton variant="primary" size="sm" type="button" onClick={() => void doIntegrityRun()}>
            Comprobar ahora
          </ArcButton>
        </div>
      </section>

      <section className="settings-card">
        <h3>Seguridad</h3>
        <form onSubmit={submitChangePassword} className="settings-form">
          <div className="field">
            <label htmlFor="set-current">Contraseña actual</label>
            <div className="field-control">
              <LockIcon />
              <input
                id="set-current"
                type="password"
                autoComplete="current-password"
                required
                value={pwCurrent}
                onChange={(e) => setPwCurrent(e.target.value)}
              />
            </div>
          </div>
          <div className="field">
            <label htmlFor="set-new">Nueva contraseña (mínimo 8)</label>
            <div className="field-control">
              <LockIcon />
              <input
                id="set-new"
                type="password"
                autoComplete="new-password"
                required
                minLength={8}
                value={pwNew}
                onChange={(e) => setPwNew(e.target.value)}
              />
            </div>
          </div>
          <div className="field">
            <label htmlFor="set-repeat">Repetir nueva contraseña</label>
            <div className="field-control">
              <LockIcon />
              <input
                id="set-repeat"
                type="password"
                autoComplete="new-password"
                required
                value={pwRepeat}
                onChange={(e) => setPwRepeat(e.target.value)}
              />
            </div>
          </div>
          <ArcButton variant="primary" type="submit">
            Cambiar contraseña
          </ArcButton>
        </form>
        <p className="confirm-text">Tus sesiones actuales siguen activas tras el cambio.</p>
      </section>

      <section className="settings-card">
        <h3>Sesiones activas</h3>
        {sessionsList.length === 0 ? (
          <p className="confirm-text">No hay sesiones registradas.</p>
        ) : (
          sessionsList.map((s: SessionOut) => (
            <div key={s.id} className="settings-row">
              <div className="share-row-main">
                <div>
                  {s.current ? 'Esta sesión' : 'Otra sesión'}
                  {s.current && <span className="chip on session-chip">Actual</span>}
                </div>
                <div className="share-row-meta">
                  Creada el {formatDate(s.created_at)} · caduca el {formatDate(s.expires_at)}
                </div>
              </div>
              {s.current ? (
                <ArcButton variant="secondary" size="sm" type="button" onClick={() => void doLogout()}>
                  Cerrar sesión
                </ArcButton>
              ) : (
                <ArcButton
                  variant="danger"
                  size="sm"
                  type="button"
                  onClick={() => {
                    void revokeSession(s.id)
                      .then(() => {
                        showToast('Sesión cerrada')
                        void loadSettings()
                      })
                      .catch((err: unknown) => handleError(err, 'No se pudo cerrar la sesión'))
                  }}
                >
                  Cerrar
                </ArcButton>
              )}
            </div>
          ))
        )}
      </section>

      <section className="settings-card">
        <h3>Uso por tipo</h3>
        {byTypeList.length === 0 ? (
          <p className="confirm-text">Todavía no hay archivos.</p>
        ) : (
          byTypeList.map((t: TypeUsage) => {
            const max = Math.max(1, ...byTypeList.map((x: TypeUsage) => x.bytes))
            return (
              <div key={t.category} className="type-row">
                <span className="type-name">{t.category}</span>
                <span className="storage-bar type-bar">
                  <span
                    className="storage-fill"
                    style={{ width: `${Math.max(3, Math.round((t.bytes / max) * 100))}%`, display: 'block' }}
                  />
                </span>
                <span className="type-meta">
                  {t.count} · {formatSize(t.bytes)}
                </span>
              </div>
            )
          })
        )}
      </section>

      <section className="settings-card">
        <h3>Actividad reciente</h3>
        {activityList.length === 0 ? (
          <p className="confirm-text">Sin actividad registrada todavía.</p>
        ) : (
          activityList.map((a: ActivityOut, i: number) => (
            <div key={i} className="settings-row">
              <div className="share-row-main">
                <div>
                  {activityLabel[a.action] ?? a.action}
                  {a.target_name ? ` · ${a.target_name}` : ''}
                </div>
                <div className="share-row-meta">
                  {formatDate(a.created_at)}
                  {a.actor && a.actor !== user.username ? ` · ${a.actor}` : ''}
                </div>
              </div>
            </div>
          ))
        )}
      </section>
    </div>
  )
}

function RestoreTestButton({ showToast, handleError }: { showToast: (msg: string) => void; handleError: (err: unknown, fallback: string) => void }) {
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState('')
  async function run() {
    setBusy(true)
    try {
      const r = await testRestoreBackup()
      const text = r.ok
        ? `Restauración de prueba correcta: ${r.files_verified}/${r.checked} archivos verificados en una carpeta temporal, tus datos intactos.`
        : 'La prueba de restauración encontró problemas.'
      setResult(text)
      showToast(text)
    } catch (err) {
      handleError(err, 'No se pudo probar la restauración')
    } finally {
      setBusy(false)
    }
  }
  return (
    <div>
      <ArcButton type="button" size="sm" loading={busy} disabled={busy} onClick={() => void run()}>
        Probar restauración
      </ArcButton>
      <p className="season-hint">
        Copia tus archivos a una carpeta temporal, verifica su integridad y la borra. No toca tus datos reales.
      </p>
      {result && <p className="confirm-text" role="status">{result}</p>}
    </div>
  )
}

function BackupWizard({ showToast, handleError }: { showToast: (msg: string) => void; handleError: (err: unknown, fallback: string) => void }) {
  const [open, setOpen] = useState(false)
  const [destination, setDestination] = useState('')
  const [frequency, setFrequency] = useState('diario')
  const [keep, setKeep] = useState(7)
  const [time, setTime] = useState('03:00')
  const [command, setCommand] = useState('')
  const [sameDisk, setSameDisk] = useState(false)
  const [confirmed, setConfirmed] = useState(false)
  const [busy, setBusy] = useState(false)

  async function preview() {
    setBusy(true)
    try {
      const r = await scheduleBackup({ destination, frequency, keep, time, confirm: false })
      setCommand(r.command)
      setSameDisk(!!r.same_disk)
    } catch (err) {
      handleError(err, 'No se pudo generar el comando de copia')
    } finally {
      setBusy(false)
    }
  }

  async function create() {
    setBusy(true)
    try {
      const r = await scheduleBackup({ destination, frequency, keep, time, confirm: confirmed })
      if (r.created) {
        showToast(`Tarea programada creada: ${r.task_name}`)
        setOpen(false)
      }
    } catch (err) {
      handleError(err, 'No se pudo crear la tarea programada')
    } finally {
      setBusy(false)
    }
  }

  if (!open) {
    return (
      <div>
        <ArcButton type="button" size="sm" onClick={() => setOpen(true)}>Asistente de copia</ArcButton>
        <p className="season-hint">Programa copias automáticas con backup.ps1: destino, frecuencia y cuántas conservar.</p>
      </div>
    )
  }
  return (
    <form className="backup-wizard" onSubmit={(e) => { e.preventDefault(); void (command ? create() : preview()) }}>
      <h4>Asistente de copia</h4>
      <label className="field">
        <span>Carpeta de destino</span>
        <input value={destination} onChange={(e) => setDestination(e.target.value)} placeholder="E:\CopiasMiDrive" required />
      </label>
      <label className="field">
        <span>Frecuencia</span>
        <select value={frequency} onChange={(e) => setFrequency(e.target.value)} aria-label="Frecuencia de la copia">
          <option value="diario">Diaria</option>
          <option value="semanal">Semanal</option>
          <option value="mensual">Mensual</option>
        </select>
      </label>
      <label className="field">
        <span>Número de copias a conservar</span>
        <input type="number" min={1} max={365} value={keep} onChange={(e) => setKeep(Number(e.target.value))} />
      </label>
      <label className="field">
        <span>Hora</span>
        <input value={time} onChange={(e) => setTime(e.target.value)} placeholder="03:00" aria-label="Hora de la copia" />
      </label>
      {command && (
        <>
          <p className="confirm-text">Este es el comando que se ejecutará. Revísalo antes de confirmar:</p>
          {sameDisk && (
            <p className="confirm-text" role="alert" style={{ color: 'var(--danger)', fontWeight: 700 }}>
              ⚠ El destino está en el mismo disco que tus datos. Esta copia no te protege si el disco falla.
            </p>
          )}
          <pre className="backup-command">{command}</pre>
          <label className="field">
            <input type="checkbox" checked={confirmed} onChange={(e) => setConfirmed(e.target.checked)} /> Entiendo y quiero crear la tarea programada «MiDrive Backup».
          </label>
        </>
      )}
      <div className="backup-wizard-actions">
        <button type="button" className="btn small" onClick={() => setOpen(false)}>Cancelar</button>
        <ArcButton type="submit" size="sm" loading={busy} disabled={busy || (command !== '' && !confirmed)}>
          {command ? 'Crear tarea programada' : 'Generar comando'}
        </ArcButton>
      </div>
    </form>
  )
}
