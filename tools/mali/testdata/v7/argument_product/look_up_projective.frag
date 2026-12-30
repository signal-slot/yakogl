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
gl_FragColor = texture2DProj(s0, vec3(sin(t.x), refract(t, v.xy, h.w))) + vec4(m2 * w.xy, 0.0, 1.0);
}
