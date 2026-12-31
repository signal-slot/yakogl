precision highp float;
varying highp vec4 v;
uniform highp vec3 u[3];
uniform int i;
void main() {
    mediump vec3 t = u[i];
    gl_FragColor = vec4(distance(t, v.zyw));
}
