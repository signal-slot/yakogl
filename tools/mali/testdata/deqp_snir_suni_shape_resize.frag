precision mediump float;
struct S { float a; vec2 b; };
uniform S w[3];
uniform float k;
void main() { gl_FragColor = vec4(w[0].b, w[1].a, k); }
