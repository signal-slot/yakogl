precision highp float;
varying highp vec4 v;
uniform highp vec3 u[3];
uniform int i;
uniform highp vec4 w;
void main() {
    mediump vec3 t = u[i] - v.xyz;
    gl_FragColor = vec4(faceforward(t, v.zyw, w.xyz), 1.0);
}
