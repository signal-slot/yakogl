attribute highp vec3 a_positionSize;
void main (void)
{
    gl_Position = vec4(a_positionSize.xy, 0.0, 1.0);
    gl_PointSize = a_positionSize.z;
}
