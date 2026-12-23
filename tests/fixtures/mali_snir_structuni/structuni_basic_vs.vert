attribute highp vec4 a_position;
varying mediump vec4 v_color;

struct S {
    highp vec4 a;
    highp float b;
    highp ivec2 c;
};
uniform highp float u_before;
uniform S s;
uniform highp vec4 u_after;

void main()
{
    gl_Position = a_position * u_before + u_after;
    v_color = s.a * s.b + vec4(vec2(s.c), 0.0, 1.0);
}
