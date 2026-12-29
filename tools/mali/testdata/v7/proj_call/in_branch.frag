precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
uniform highp sampler2D s;
void main() {
vec4 r = v;
if (v.x > 0.5) {
r = texture2DProj(s, normalize(abs(v.xyz * h.xyz)));
}
gl_FragColor = r;
}
