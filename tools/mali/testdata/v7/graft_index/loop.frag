precision highp float;
varying highp vec4 v;
uniform highp vec3 u[3];
void main() {
    vec3 s = vec3(0.0);
    for (int j = 0; j < 3; j++) {
        mediump vec3 t = u[j] - v.xyz;
        s += reflect(t, v.zyw);
    }
    gl_FragColor = vec4(s, 1.0);
}
