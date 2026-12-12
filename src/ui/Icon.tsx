import { Button } from '@gpuix/solid'
import { C, ICONS, type IconName, type IconWeight } from './tokens'

export function Icon(props: {
  name: IconName
  size?: number
  color: string
  weight?: IconWeight
}) {
  return (
    <svg
      source={ICONS[props.name][props.weight ?? 'regular']}
      style={{
        width: props.size ?? 18,
        height: props.size ?? 18,
        flexShrink: 0,
        color: props.color,
      }}
    />
  )
}

export function IconButton(props: {
  icon: IconName
  onClick?: () => void
  testId?: string
  ariaLabel?: string
  active?: boolean
  disabled?: boolean
  size?: number
  iconSize?: number
  weight?: IconWeight
  color?: string
}) {
  const dim = props.size ?? 28
  const glyphSize = props.iconSize ?? Math.max(14, Math.round(dim * 0.64))
  return (
    <Button
      testId={props.testId}
      aria-label={props.ariaLabel}
      disabled={props.disabled}
      onClick={props.onClick}
      style={{
        width: dim,
        height: dim,
        flexShrink: 0,
        borderRadius: 6,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        cursor: props.disabled ? 'default' : 'pointer',
        opacity: props.disabled ? 0.35 : 1,
        backgroundColor: props.active ? C.active : undefined,
        borderWidth: props.active ? 1 : 0,
        borderColor: props.active ? C.borderStrong : undefined,
        hover: props.disabled || props.active ? undefined : { backgroundColor: C.hover },
        active: props.disabled ? undefined : { backgroundColor: C.active },
      }}
    >
      <Icon
        name={props.icon}
        size={glyphSize}
        weight={props.weight ?? (props.active ? 'bold' : 'regular')}
        color={props.active ? C.accent : (props.color ?? C.secondary)}
      />
    </Button>
  )
}
