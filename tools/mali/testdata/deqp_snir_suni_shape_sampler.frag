precision mediump float;
struct S { float a; sampler2D s; vec2 b; };
uniform S u;
void main() { gl_FragColor = texture2D(u.s, u.b) * u.a; }
