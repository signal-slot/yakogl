precision highp float;
varying highp vec4 v;
uniform vec4 u[3];
uniform int n;
uniform sampler2D s;
uniform sampler2D t;
void main() {
    gl_FragColor = v;
    if (u[int(texture2D(t, v.xy).x)].x > dot(u[int(texture2D(t, v.xy).y)], v)) gl_FragColor = v.yxzw;
}
