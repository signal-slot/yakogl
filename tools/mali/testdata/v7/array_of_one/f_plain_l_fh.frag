precision highp float;
uniform highp float u[1];
uniform highp vec4 w;
uniform float k;
uniform int n;
void main() {
    vec4 r = vec4(0.0);
    for (int i = 0; i < 1; i++) r += vec4(u[i]);
    gl_FragColor = r;
}
