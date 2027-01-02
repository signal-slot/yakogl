precision mediump float;
uniform mediump mat4 u[1];
uniform mediump mat4 q;
uniform highp vec4 w;
uniform highp float k;
void main() {
    vec4 r = vec4(0.0);
    mat4 l = u[0]; if (k > 0.5) l = q; r = l*w;
    gl_FragColor = r;
}
