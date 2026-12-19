// Small shared helpers and the accessible switch widget.
function mssCopy(text) {
  try { if (typeof navigator !== 'undefined' && navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(String(text)); } catch (error) { /* clipboard unavailable */ }
}
function mssPidColor(pid) {
  const hue = (Number(pid) * 47 + 12) % 360;
  return `hsl(${hue}, 62%, 55%)`;
}
function MSSDebugToggle(value, onChange) {
  return h('button', {
    type: 'button',
    className: 'mss-switch',
    role: 'switch',
    'aria-checked': Boolean(value),
    'aria-label': tx('debugMode'),
    onClick: () => onChange(!value)
  }, h('span', { className: 'mss-switch-knob', 'aria-hidden': 'true' }));
}
// A toggle chip: one selectable option in a small multi-select group (e.g.
function MSSChip(props) {
  const { label, checked, disabled, onClick } = props;
  return h('button', {
    type: 'button',
    className: `mss-chip${checked ? ' mss-chip-on' : ''}`,
    role: 'checkbox',
    'aria-checked': Boolean(checked),
    disabled: Boolean(disabled),
    title: label,
    onClick
  }, h('span', { className: 'mss-chip-dot', 'aria-hidden': 'true' }), h('span', { className: 'mss-chip-label' }, label));
}
// A numeric slider.
function MSSSlider(props) {
  const R = MSSReact;
  const { label, min, max, step, value, format, disabled, onChange } = props;
  const [draft, setDraft] = R.useState(Number(value));
  // Re-sync the draft to the authoritative value only when it changes from outside (initial load or the echo after a commit).
  R.useEffect(() => { setDraft(Number(value)); }, [value]);
  const text = format ? format(draft) : String(draft);
  const commit = () => { const next = Number(draft); if (next !== Number(value)) onChange(next); };
  // Fill percentage drives the green portion of the track (see .mss-range::-webkit-slider-runnable- track).
  const span = Number(max) - Number(min);
  const pct = span > 0 ? Math.min(100, Math.max(0, ((Number(draft) - Number(min)) / span) * 100)) : 0;
  return h('div', { className: 'mss-slider' },
    h('input', {
      className: 'mss-range',
      type: 'range',
      min, max, step,
      value: draft,
      disabled: Boolean(disabled),
      'aria-label': label,
      'aria-valuetext': text,
      style: { '--pct': `${pct}%` },
      onChange: event => setDraft(Number(event.target.value)),
      onPointerUp: commit,
      onKeyUp: commit,
      onBlur: commit
    }),
    h('span', { className: 'mss-slider-value' }, text)
  );
}
// A labelled settings row: a fixed-width label column beside a control column.
function MSSSettingRow(props) {
  const { label, description, controlProps, children } = props;
  return h('div', { className: 'mss-setting' },
    h('div', { className: 'mss-setting-label' },
      h('span', { className: 'mss-setting-name' }, label),
      description ? h('span', { className: 'mss-setting-desc' }, description) : null
    ),
    h('div', Object.assign({ className: 'mss-setting-control' }, controlProps), children)
  );
}
// A single segmented-control button used by the hero's mode picker.
function MSSSegButton(props) {
  const { label, iconName, active, disabled, iconOnly, onClick } = props;
  return h('button', {
    type: 'button',
    className: `mss-seg-btn${active ? ' mss-on' : ''}${iconOnly ? ' mss-mode-btn' : ''}`,
    'aria-pressed': Boolean(active),
    'aria-label': label,
    disabled: Boolean(disabled),
    title: label,
    onClick
  }, MSSIcon(iconName), iconOnly ? null : h('span', { className: 'mss-seg-label' }, label));
}
