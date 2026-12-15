uniform highp vec2 uniformValue;
void main (void)
{
    gl_FragColor = vec4(uniformValue.x);
}
