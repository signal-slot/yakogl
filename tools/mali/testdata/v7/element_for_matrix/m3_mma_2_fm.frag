precision mediump float;
uniform mediump mat3 u[2];
uniform mediump mat3 q;
uniform highp vec4 w;
uniform highp float k;
void main() {
    vec4 r = vec4(0.0);
    mat3 l = q; l *= u[1]; r = vec4(l*w.xyz,1.0);
    gl_FragColor = r;
}
