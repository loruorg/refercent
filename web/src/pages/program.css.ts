import global from '../styles/global.css?inline';
import portal from '../portal/style.css?inline';

export function GET() {
  return new Response(global + '\n' + portal, {
    headers: { 'Content-Type': 'text/css; charset=utf-8' },
  });
}
