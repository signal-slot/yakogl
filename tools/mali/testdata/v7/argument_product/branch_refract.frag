precision mediump float;
varying highp vec4 v;
varying mediump vec4 w;
uniform vec4 u;
uniform highp vec4 h;
uniform int n;
uniform bool q;
uniform mat2 m2;
uniform mat3 m3;
vec4 r = vec4(0.0);
uniform sampler2D s0;
float f(float x) { return x > 0.5 ? x * 0.5 : x; }
vec2 g(vec2 a) { return a * a.yx; }
void main() {
vec2 t0 = m2 * v.yw;
vec2 s = w.xy;
if (w.x > 0.5) s = refract(normalize(w.xw), normalize(abs(t0)), h.w);
gl_FragColor = vec4(s, 0.0, 1.0);
}
