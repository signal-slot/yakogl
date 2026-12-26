attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_color;
uniform int ui_one;

struct S {
    mediump float    a;
    mediump vec3    b;
    sampler2D        c;
};
uniform S s[2];

void main (void)
{
    v_color = vec4(texture2D(s[1].c, a_coords.xy * s[0].b.xy + s[1].b.z).rgb, s[0].a);
    gl_Position = a_position;
}
