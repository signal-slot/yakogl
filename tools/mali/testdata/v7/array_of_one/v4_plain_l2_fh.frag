precision highp float;
uniform highp vec4 u[1];
uniform highp vec4 w;
uniform float k;
uniform int n;
void main() {
    vec4 r = vec4(0.0);
    for (int i = 0; i < 1; i++) { if (k > 0.5) r += u[i]; r += u[0]; }
    gl_FragColor = r;
}
