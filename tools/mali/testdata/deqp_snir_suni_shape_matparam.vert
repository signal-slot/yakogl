attribute highp vec4 a_position;
varying mediump float v;
struct S { mediump mat2 m; };
uniform S u;
mediump float pick (mediump mat2 a) { return a[1].x - a[0].y; }
void main() { gl_Position = a_position; v = a_position.x * pick(u.m); }
