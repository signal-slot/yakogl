precision highp float;
varying highp vec4 v;
uniform float z[3];
uniform int i;
void main() {
    mediump vec3 t = v.xyz * z[i];
    gl_FragColor = vec4(reflect(t, v.zyw), 1.0);
}
