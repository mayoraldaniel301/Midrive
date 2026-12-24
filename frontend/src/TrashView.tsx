import VirtualizedItems from './VirtualizedItems'

export default function TrashView({
  count,
  renderItem,
  resetKey,
}: {
  count: number
  renderItem: (index: number) => React.ReactNode
  resetKey: string
}) {
  return <VirtualizedItems count={count} listMode renderItem={renderItem} resetKey={resetKey} />
}
