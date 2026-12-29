precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
uniform highp sampler2D s;
vec4 r = vec4(0.0);
void f() {
vec3 t = v.xyz * h.xyz;
r += texture2DProj(s, normalize(abs(t)));
}
void main() {
f();
gl_FragColor = r;
}
