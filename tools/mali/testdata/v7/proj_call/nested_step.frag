precision highp float;
varying highp vec4 v;
uniform highp vec4 h;
uniform highp sampler2D s;
void main() {
vec3 t = v.xyz * h.xyz;
gl_FragColor = texture2DProj(s, step(abs(t), normalize(v.yzw)) + 0.5);
}
