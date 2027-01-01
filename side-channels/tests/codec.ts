import { introCodec } from 'home-intro-codec'
import { bytes, record, boundedUtf8, list, u64, bool } from 'psio-types'
const join = record('Join', { room: boundedUtf8(31), key: bytes })
const signal = record('Signal', {
  peer: u64,
  attempt: u64,
  answer: bool,
  description: boundedUtf8(3800),
})
const member = record('Member', { id: u64, key: bytes })
const roster = record('Roster', {
  id: u64,
  members: list(member),
  left: list(u64),
  inbox: list(signal),
})
export const codecs = { join, signal, roster, introCodec }
