precision highp float;
varying highp vec4 v;
uniform highp vec3 u[3];
uniform int i;
void main() {
    mediump vec3 t = u[i + 1] - v.xyz;
    gl_FragColor = vec4(reflect(t, v.zyw), 1.0);
}
