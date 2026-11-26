// Read-only probe of the T1 page, evaluated in the page. An item's state (its row's `completed` class and its
// icon) is reported apart from its toggle's label, which names the next action, not the state.
module.exports = function outcome() {
  const rows = [...document.querySelectorAll('.item')].map(r => {
    const toggle = r.querySelector('button.toggles');
    const icon = toggle && toggle.querySelector('i');
    return {
      name: (r.querySelector('.name') || {}).textContent?.trim() ?? null,
      completed_state: r.classList.contains('completed'),
      row_class: r.className,
      icon: icon ? icon.className : null,
      toggle_next_action: toggle ? toggle.getAttribute('aria-label') : null,
      remove_label: (r.querySelector('.remove button') || { getAttribute: () => null }).getAttribute('aria-label'),
    };
  });
  const input = document.querySelector('input[placeholder="New Item"]');
  const submit = document.querySelector('form button[type="submit"]');
  return {
    url: location.href,
    row_count: rows.length,
    rows,
    new_item_value: input ? input.value : null,
    submit: submit ? { text: submit.textContent.trim(), disabled: submit.disabled } : null,
    empty_message: document.body.textContent.includes('No items yet! Add one above!'),
    loading: document.body.textContent.trim() === 'Loading...',
  };
};
