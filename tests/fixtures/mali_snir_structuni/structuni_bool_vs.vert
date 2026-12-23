attribute highp vec4 a_position;
varying mediump vec4 v_color;

struct B {
    bool x;
    bvec3 y;
    highp int z;
};
uniform B b;

void main()
{
    gl_Position = a_position;
    v_color = vec4(0.0);
    if (b.x)
        v_color.x = 1.0;
    if (b.y.z)
        v_color.y = float(b.z);
}
