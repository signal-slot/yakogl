precision mediump float;
varying vec4 v;
struct T { vec4 w[3]; float k; };
uniform T t;
vec4 f(T a, vec4 x) { return (a.w[0] + a.w[1] * x + a.w[2] * x * x) * a.k; }
void main() { gl_FragColor = f(t, v); }
