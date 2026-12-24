import type { FileInfo } from './api'

export interface OfflineEntry {
  key: string
  owner: string
  item: FileInfo
  path: string
  savedAt: string
  blob?: Blob
}

const DB_NAME = 'midrive-offline'
const DB_VERSION = 1
const STORE = 'entries'

function openDb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DB_NAME, DB_VERSION)
    request.onupgradeneeded = () => {
      if (!request.result.objectStoreNames.contains(STORE)) {
        request.result.createObjectStore(STORE, { keyPath: 'key' })
      }
    }
    request.onsuccess = () => resolve(request.result)
    request.onerror = () => reject(request.error)
  })
}

function transaction<T>(
  mode: IDBTransactionMode,
  run: (store: IDBObjectStore, resolve: (value: T) => void, reject: (reason?: unknown) => void) => void,
): Promise<T> {
  return openDb().then((db) => new Promise<T>((resolve, reject) => {
    const tx = db.transaction(STORE, mode)
    run(tx.objectStore(STORE), resolve, reject)
    tx.oncomplete = () => db.close()
    tx.onerror = () => {
      db.close()
      reject(tx.error)
    }
  }))
}

export function offlineKey(owner: string, id: string): string {
  return `${owner}:${id}`
}

export async function listOffline(owner: string): Promise<OfflineEntry[]> {
  return transaction<OfflineEntry[]>('readonly', (store, resolve, reject) => {
    const request = store.getAll()
    request.onsuccess = () => resolve((request.result as OfflineEntry[]).filter((entry) => entry.owner === owner))
    request.onerror = () => reject(request.error)
  })
}

export async function saveOfflineEntry(entry: OfflineEntry): Promise<void> {
  await transaction<void>('readwrite', (store, resolve, reject) => {
    const request = store.put(entry)
    request.onsuccess = () => resolve()
    request.onerror = () => reject(request.error)
  })
}

export async function removeOfflineEntry(owner: string, id: string): Promise<void> {
  await transaction<void>('readwrite', (store, resolve, reject) => {
    const request = store.delete(offlineKey(owner, id))
    request.onsuccess = () => resolve()
    request.onerror = () => reject(request.error)
  })
}

export async function clearOffline(owner: string): Promise<void> {
  const entries = await listOffline(owner)
  await transaction<void>('readwrite', (store, resolve, reject) => {
    let remaining = entries.length
    if (remaining === 0) {
      resolve()
      return
    }
    for (const entry of entries) {
      const request = store.delete(entry.key)
      request.onsuccess = () => {
        remaining -= 1
        if (remaining === 0) resolve()
      }
      request.onerror = () => reject(request.error)
    }
  })
}

export function offlineUsage(entries: OfflineEntry[]): number {
  return entries.reduce((sum, entry) => sum + (entry.blob?.size ?? 0), 0)
}

export async function requestPersistentStorage(): Promise<boolean> {
  try {
    return typeof navigator.storage?.persist === 'function' ? await navigator.storage.persist() : false
  } catch {
    return false
  }
}

export async function estimateStorage(): Promise<StorageEstimate | null> {
  try {
    return navigator.storage?.estimate ? await navigator.storage.estimate() : null
  } catch {
    return null
  }
}

