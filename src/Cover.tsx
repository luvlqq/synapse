import { Activity, Bell, CalendarDays, ChartNoAxesCombined, CreditCard, Flame, Globe } from "lucide-react"

const icons = new Map([
  ["bookings", CalendarDays],
  ["payments", CreditCard],
  ["notifications", Bell],
  ["web", Globe],
  ["prometheus", Flame],
  ["keda", Activity],
  ["prometheus-adapter", ChartNoAxesCombined],
])

export function Cover({ id }: { id: string }) {
  const Icon = icons.get(id)
  return (
    <span aria-hidden="true" className="cover" data-service={id}>
      {Icon ? <Icon /> : id.slice(0, 2).toUpperCase()}
    </span>
  )
}
