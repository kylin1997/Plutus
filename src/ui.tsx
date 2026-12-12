import { useId, useLayoutEffect, useRef, type ComponentProps, type ReactNode } from 'react'
import { cva, type VariantProps } from 'class-variance-authority'
import { X } from 'lucide-react'

// shadcn/ui Button variants with Plutus' native control sizes.
const variants = cva('btn', {
  variants: {variant:{default:'primary',outline:'outline',ghost:'ghost',destructive:'destructive'}},
  defaultVariants:{variant:'default'}
})
export function Button({variant, className, type='button', ...props}: ComponentProps<'button'> & VariantProps<typeof variants>) {
  return <button type={type} data-slot="button" className={variants({variant,className})} {...props}/>
}
export function Field({label,children}:{label:ReactNode;children:ReactNode}) {
  return <label className="form-field"><span>{label}</span>{children}</label>
}
export function Modal({title,onClose,children}:{title:string;onClose:()=>void;children:ReactNode}) {
  const ref=useRef<HTMLDialogElement>(null)
  const heading=useId()
  useLayoutEffect(()=>{
    const dialog=ref.current!
    dialog.showModal()
    dialog.querySelector<HTMLElement>('[autofocus],input:not([type=checkbox]),textarea')?.focus()
    return ()=>dialog.close()
  },[])
  return <dialog ref={ref} aria-labelledby={heading} onCancel={e=>{e.preventDefault();onClose()}}>
    <header className="dialog-header"><h2 id={heading}>{title}</h2>
      <Button variant="ghost" onClick={onClose} aria-label="关闭"><X/></Button>
    </header>
    <div className="dialog-body">{children}</div>
  </dialog>
}
