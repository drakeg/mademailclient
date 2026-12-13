// Local, loaded-message search. No network requests or dynamic expressions.
const lower = value => String(value ?? '').toLowerCase();
export function compileMailSearch(query) {
  const tokens = String(query ?? '').match(/(?:[^\s"]|"[^"]*")+/g) ?? [];
  const predicates = tokens.map(raw => {
    const negate = raw.startsWith('-') && raw.length > 1;
    const token = (negate ? raw.slice(1) : raw).replaceAll('"', '');
    const match = /^([a-z]+):(.*)$/i.exec(token);
    const field = lower(match?.[1]), value = lower(match?.[2]);
    let predicate;
    if (value && ['from','to','subject'].includes(field)) {
      predicate = m => (field === 'from' ? [m.from,m.email] : [m[field]]).some(v => lower(v).includes(value));
    } else if (field === 'has' && value === 'attachment') {
      predicate = m => Boolean(m.hasAttachment || m.attachments?.length || m.attachment);
    } else if (field === 'is' && ['unread','read','flagged'].includes(value)) {
      predicate = m => value === 'flagged' ? Boolean(m.flagged) : Boolean(m.unread) === (value === 'unread');
    } else {
      predicate = m => [m.from,m.email,m.to,m.subject,m.body].some(v => lower(v).includes(lower(token)));
    }
    return negate ? m => !predicate(m) : predicate;
  });
  return message => predicates.every(predicate => predicate(message));
}
