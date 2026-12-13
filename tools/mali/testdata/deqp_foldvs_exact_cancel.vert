attribute highp vec4 a_position;
attribute highp vec4 a_in0;
varying mediump vec4 v_color;
invariant gl_Position;

void main()
{
    gl_Position = -a_position + (a_position + a_in0);
    v_color = a_in0;
}
