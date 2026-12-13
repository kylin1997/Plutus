import { useState, type ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Button, Modal } from './ui'

export type StorageLocation = {
  directory: string
  default_directory: string
  can_relocate: boolean
  hidden_amounts: boolean | null
}

type Destination = { directory: string; from: string }
type MigrationResult = { directory: string; cleanup_warning: string | null }

export default function Settings({ storage, onMoved, softwareUpdate, children }: {
  storage?: StorageLocation
  onMoved: (directory: string) => void
  softwareUpdate?: ReactNode
  children: ReactNode
}) {
  const [destination, setDestination] = useState<Destination>()
  const [picking, setPicking] = useState(false)
  const [moving, setMoving] = useState(false)
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')

  function propose(directory: string, from: string) {
    setMessage('')
    setError('')
    if (directory === from) {
      setMessage('当前已使用这个目录。')
      return
    }
    setDestination({ directory, from })
  }

  async function pick(from: string) {
    setPicking(true)
    setMessage('')
    setError('')
    try {
      const directory = await invoke<string | null>('pick_data_directory')
      if (directory) propose(directory, from)
    } catch (err) {
      setError(String(err))
    } finally {
      setPicking(false)
    }
  }

  async function relocate(target: Destination) {
    setMoving(true)
    setError('')
    try {
      const result = await invoke<MigrationResult>('relocate_data_directory', {
        directory: target.directory,
      })
      onMoved(result.directory)
      setDestination(undefined)
      setMessage('已启用新目录。')
      setError(result.cleanup_warning ?? '')
    } catch (err) {
      setError(String(err))
    } finally {
      setMoving(false)
    }
  }

  function closeConfirmation() {
    if (moving) return
    setDestination(undefined)
    setError('')
  }

  return <>
    <h1>设置</h1>
    <section className="settings-data" aria-labelledby="settings-data-heading">
      <h2 id="settings-data-heading">数据</h2>
      {storage?.can_relocate && <section className="card storage-location">
        <h3>存放目录</h3>
        <dl>
          <dt>当前目录</dt><dd>{storage.directory}</dd>
          <dt>默认目录</dt><dd>{storage.default_directory}</dd>
        </dl>
        <div className="actions">
          <Button variant="outline" disabled={picking || moving} onClick={() => pick(storage.directory)}>更改目录</Button>
          <Button variant="ghost" disabled={picking || moving || storage.directory === storage.default_directory}
            onClick={() => propose(storage.default_directory, storage.directory)}>恢复默认</Button>
        </div>
        {message && <p role="status">{message}</p>}
        {error && !destination && <p role="alert">{error}</p>}
      </section>}
      {children}
    </section>
    {softwareUpdate}
    {destination && <Modal title="迁移账本与配置" onClose={closeConfirmation}>
      <dl className="migration-paths">
        <dt>原目录</dt><dd>{destination.from}</dd>
        <dt>新目录</dt><dd>{destination.directory}</dd>
      </dl>
      <p>迁移成功后，Plutus 会删除原目录中的账本和配置。原目录清空后会一并删除。其他文件会保留。</p>
      {error && <p role="alert">{error}</p>}
      {moving && <p role="status">正在迁移…</p>}
      <div className="actions">
        <Button variant="outline" onClick={closeConfirmation} disabled={moving}>取消</Button>
        <Button variant="destructive" onClick={() => relocate(destination)} disabled={moving}>迁移并删除原数据</Button>
      </div>
    </Modal>}
  </>
}
