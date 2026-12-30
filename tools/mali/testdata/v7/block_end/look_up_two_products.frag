precision mediump float;
varying highp vec4 v;
varying mediump vec4 w;
uniform highp vec4 h;
uniform mat2 m2;
uniform vec3 y[3];
uniform sampler2D s0;
uniform highp sampler2D s1;
uniform samplerCube s2;
void main() {
vec2 t = m2 * v.wy;
vec2 u = m2 * w.xy;
gl_FragColor = texture2D(s0, refract(t, normalize(u), h.w));
}
