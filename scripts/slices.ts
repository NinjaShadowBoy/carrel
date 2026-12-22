import { selection } from '../web/scripts/slices'
const { hex, names } = selection(process.argv[2] ?? process.env.CARREL_SLICES)
console.log(hex + ' ' + (names.join(',') || '-') + ' ' + (hex === selection().hex ? 'dist' : '.variants/' + hex + '/dist'))
