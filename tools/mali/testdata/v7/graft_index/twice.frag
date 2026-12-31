precision highp float;
varying highp vec4 v;
uniform highp vec3 u[3];
uniform int i;
void main() {
    mediump vec3 t = u[i] * 2.0;
    gl_FragColor = vec4(reflect(t, v.zyw), 1.0);
}
