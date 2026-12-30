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
float s = v.x * h.y;
vec2 t = m2 * v.wy * reflect(vec2(s), v.yy);
gl_FragColor = texture2D(s0, refract(texture2D(s1, t, 1.5).xy, v.xy, h.w));
}
