attribute highp vec4 a_position;
attribute highp vec4 a_h;
varying highp vec4 v_h;
uniform highp vec4 u_h;
uniform highp int u_i;
uniform mediump int u_k;
struct T { highp float a; highp vec2 b[2]; highp vec3 c; };
void main()
{
    T t[6];
    t[0].a = a_h.x; t[0].b[0] = a_h.xy; t[0].b[1] = a_h.zw; t[0].c = a_h.xyz;
    t[1].a = u_h.x; t[1].b[0] = u_h.xy; t[1].b[1] = u_h.zw; t[1].c = u_h.xyz;
    t[2].a = a_h.y; t[2].b[0] = a_h.yx; t[2].b[1] = a_h.wz; t[2].c = a_h.wyz;
    t[3] = t[0]; t[4] = t[1]; t[5] = t[2];
    gl_Position = a_position;
    v_h = vec4(t[u_i].b[u_k], t[u_k].a, t[u_i].c.y);
}
