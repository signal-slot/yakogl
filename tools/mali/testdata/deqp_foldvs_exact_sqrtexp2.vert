attribute highp vec4 a_position;
attribute highp vec4 a_in0;
varying mediump vec4 v_color;
invariant gl_Position;

void main()
{
    gl_Position = vec4(sqrt(exp2(a_position.x)), a_position.yzw);
    v_color = a_in0;
}
