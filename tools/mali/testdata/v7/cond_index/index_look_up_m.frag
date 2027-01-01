precision mediump float;
varying highp vec4 v;
uniform vec4 u[3];
uniform int n;
uniform sampler2D s;
uniform sampler2D t;
void main() {
    gl_FragColor = v;
    if (v.x > texture2D(s, u[int(texture2D(t, v.xy).x)].zy).x) gl_FragColor = v.yxzw;
}
