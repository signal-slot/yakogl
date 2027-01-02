precision highp float;
varying highp vec4 v;
varying mediump vec4 w;
uniform highp mat4 m4;
uniform highp mat4 n4;
void main() {
    vec4 o = v;
    if ((n4 * v.xyzw).x > (m4 * v.yyzw).y && (n4 * v.zyzw).z > (m4 * v.wyzw).w && (n4 * v.xzzw).x > (m4 * v.yzzw).y && (n4 * v.zzzw).z > (m4 * v.wzzw).w && (n4 * v.xwzw).x > (m4 * v.ywzw).y && (n4 * v.zwzw).z > (m4 * v.wwzw).w && (n4 * v.xxzw).x > (m4 * v.yxzw).y && (n4 * v.zxzw).z > (m4 * v.wxzw).w && (n4 * v.xyww).x > 0.5) o = w;
    gl_FragColor = o;
}
