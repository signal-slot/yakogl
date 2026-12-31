precision mediump float;
varying highp vec4 v;
uniform vec4 u[3];
uniform int n;
uniform sampler2D s;
void main() {
    gl_FragColor = pow(texture2D(s, u[n > 1 ? 1 : 2].zy), texture2D(s, u[n > 1 ? 1 : 2].zy).yxzw);
}
