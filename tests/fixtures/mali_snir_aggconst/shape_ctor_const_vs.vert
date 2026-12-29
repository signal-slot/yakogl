attribute highp vec4 a_position;
varying highp vec4 v_c;
struct S
{
    float a;
    vec2 b;
    bool c;
};
void main()
{
    S s = S(1.0, vec2(2.0, -0.5), true);
    v_c = vec4(s.a, s.b, s.c ? a_position.x : 0.25);
    gl_Position = a_position;
}
