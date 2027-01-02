precision mediump float;
uniform mediump mat3 u[1];
uniform mediump mat3 q;
uniform highp vec4 w;
uniform highp float k;
void main() {
    vec4 r = vec4(0.0);
    vec3 a = w.xyz; a *= u[0]; r = vec4(a,1.0);
    gl_FragColor = r;
}
