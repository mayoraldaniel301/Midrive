import { useEffect, useRef, useState } from 'react'
import { useWindowVirtualizer } from '@tanstack/react-virtual'

export default function VirtualizedItems({
  count,
  listMode,
  renderItem,
  resetKey,
}: {
  count: number
  listMode: boolean
  renderItem: (index: number) => React.ReactNode
  resetKey: string
}) {
  const ref = useRef<HTMLDivElement | null>(null)
  const [columns, setColumns] = useState(1)
  const minCardWidth = typeof window !== 'undefined' && window.innerWidth >= 720 ? 168 : 124

  const virtualizer = useWindowVirtualizer({
    count: listMode ? count : Math.ceil(count / columns),
    estimateSize: () => (listMode ? 78 : 205),
    overscan: 4,
    getItemKey: (index) => `${resetKey}:${index}`,
  })

  useEffect(() => {
    if (!ref.current || listMode) return
    const node = ref.current
    const update = () => {
      const gap = 12
      setColumns(Math.max(1, Math.floor((node.clientWidth + gap) / (minCardWidth + gap))))
      virtualizer.measure()
    }
    update()
    const observer = new ResizeObserver(update)
    observer.observe(node)
    return () => observer.disconnect()
  }, [listMode, minCardWidth, virtualizer])

  return (
    <div className={`virtual-list ${listMode ? 'virtual-list-mode' : 'virtual-grid-mode'}`} ref={ref}>
      <div style={{ height: `${virtualizer.getTotalSize()}px`, position: 'relative', width: '100%' }}>
        {virtualizer.getVirtualItems().map((row) => (
          <div
            key={row.key}
            ref={virtualizer.measureElement}
            data-index={row.index}
            className={listMode ? 'virtual-row-list' : 'virtual-row-grid'}
            style={{
              position: 'absolute',
              top: 0,
              left: 0,
              width: '100%',
              transform: `translateY(${row.start}px)`,
              ...(listMode ? {} : { gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }),
            }}
          >
            {listMode
              ? renderItem(row.index)
              : Array.from({ length: Math.min(columns, count - row.index * columns) }, (_, col) =>
                  renderItem(row.index * columns + col),
                )}
          </div>
        ))}
      </div>
    </div>
  )
}
