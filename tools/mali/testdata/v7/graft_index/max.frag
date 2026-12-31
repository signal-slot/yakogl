precision highp float;
varying highp vec4 v;
uniform highp vec3 u[3];
uniform int i;
uniform highp vec4 w;
void main() {
    mediump vec3 t = max(u[i], w.xyz);
    gl_FragColor = vec4(reflect(t, v.zyw), 1.0);
}
